# Interleaved batches: round-robin over running batches

Date: 2026-12-11
Status: design (spec only — implementation follows separately)
Issue: sapphire-turtle/corundum-framework#155

## Problem

One worker thread runs every job. `Shared::run` takes a `Job` off the queue and runs it to
completion — every operation of a batch, children included — before taking the next job.
A large batch (ten thousand moves) therefore blocks every small one (a single rename) for
its whole duration.

This is felt in two places:

- **asteria**: while the MCP agent organizes a library, client-side metadata edits and
  ratings stall for tens of seconds. Before the Journal migration, asteria queued
  operations one by one, interleaving other writes between them; the migration gave that
  up.
- **corundum's generic explorer**: during a big folder copy or trash move, a user's small
  rename waits.

## Current behaviour, pinned down

Facts the design must preserve or deliberately change (from
`crates/corundum-framework-journal/src/journal.rs` on `main`):

1. `Job::Batch` and `Job::Compensate` are executed to completion, one job at a time
   (`Shared::run`).
2. A compensation's plans are built **when it runs**, from the target's recorded ops;
   its begin is written at submit time. A compensation for a *running* batch is simply
   queued and reads the target after it ended — the guarantee that makes this safe is
   "a batch still running is never passed over" on the stacks.
3. `State::reserved` holds the targets of queued or running compensations; `undo::check`
   refuses to undo a reserved or already-undone batch (`AlreadyUndone`).
4. The worker holds `&Shared` only — the `SyncSender<Job>` lives in the queue, so the
   worker does not keep it alive; the queue closes when the last `Handle` is dropped, and
   the worker drains it.
5. The worker calls the store **under `State`'s mutex** (`append` locks; `run_compensation`
   reads the target batch under the lock).
6. `BatchEnd` carries `done` / `skipped` / `interrupted`; `undo::did_nothing` reads
   `complete && done == 0` from the summary.
7. `wait` / `wait_timeout` (PR #168) wait on the `ended` Condvar, notified after each
   `BatchEnd`.

## Approaches considered

### A. Round-robin scheduling inside the worker (chosen)

The worker keeps up to N active batches; between two jobs it takes one operation from each
active batch in turn. The queue itself stays a plain FIFO of jobs; scheduling state lives
in the worker.

- Pro: no change to the store, to the record format, or to the public submit path.
  `status`, `wait`, `history`, the stacks all keep working — records of several batches
  interleave in the log, which every store already tolerates because every record carries
  its `batch_id`.
- Pro: the interleaving bound (N) and the fairness policy are worker-local.
- Con: the worker must hold partial progress (operation index, child stack, counters,
  target's read position) for up to N batches.

### B. Multiple worker threads

Give the journal a thread pool. Rejected: operations apply against a shared context `C`
under the journal's assumption of serial execution; N threads would need the context and
the store to be internally thread-safe, which is a much larger contract change for every
downstream store (`JsonlStore`, memory stores, asteria's). Round-robin on one thread
interleaves *responsiveness* without touching that contract.

### C. Operation-level queue (scheduler outside the journal)

Re-queue each operation as its own job. Rejected: children, per-batch counters and the
`BatchEnd` bookkeeping would have to move out of the worker; the queue would carry
per-op jobs and lose the "whole batch queued at once" shape that keeps `Busy` and
backpressure meaningful.

## Design

### 1. Scheduling state

A new worker-local structure (not in `Shared`, not behind the mutex):

```rust
/// One batch the worker is partway through.
struct Active {
    batch_id: BatchId,
    /// The batch's plans, not yet applied.
    remaining: Vec<(Planned, Option<OpId>, usize)>, // (plan, parent, depth)
    end: BatchEnd,
    /// For a compensation: the target and its read position.
    target: Option<(BatchId, Vec<Inverse>)>, // built on first turn
}
```

- `Active` holds a work list of `(Planned, parent, depth)` triples. A turn pops the
  first entry, runs it, and pushes its children (depth + 1) back onto the front of the
  same list — so children run on the batch's own turn, depth-first, exactly as
  `run_op` does today.
- `Job::Batch` becomes an `Active` with `remaining` filled from the ops.
- `Job::Compensate` becomes an `Active` with `target = Some((id, not-yet-read))`; its
  inverses are built on its first turn (the target is guaranteed finished by then —
  see reservation below).
- The round-robin order is a `VecDeque<Active>`; a turn moves the batch to the back.
  FIFO fairness among same-size batches is preserved.

### 2. Concurrency bound

`JournalConfig` gains:

```rust
/// How many batches the worker runs at once, interleaved. 0 is taken as 1.
pub max_running: usize,   // default 4
```

When the deque holds `max_running` batches, the worker blocks on the job queue
(`queue.recv()`) as today — a batch beyond the bound waits until one ends. This keeps
the current behaviour visible: with `max_running = 1` the journal behaves exactly as
before, which doubles as a regression knob for tests.

`submit` / `compensate` do not change: they write the begin and queue the job under the
lock, as now. A compensation queued while its target is running still cannot pass it over
(reservation), so it simply runs later.

### 3. Ordering and overlap between batches

No path-level conflict tracking (the issue's "案: key" option) in this first step:

- **Why**: `OpKind` implementations live downstream (fs, asteria); a `keys()` requirement
  on the `Operation` trait is an API change across every implementation. The check-time
  guard already prevents a *later* batch from applying on stale assumptions, which is the
  correctness-relevant half of interleaving: each operation is `check`ed and applied on
  its own turn, immediately before application, outside the lock.
- **What can still change**: two batches touching the same file may apply in an order
  different from their submit order. That was already true across queue boundaries in
  the sense that both are checked at apply time; the visible difference is that a later
  small batch may now land *between* two operations of an earlier large one. Callers that
  need strict ordering keep submitting one batch (or set `max_running = 1`).
- Recorded as a known consequence in the crate docs, with a follow-up option: an
  optional `fn overlap_key(&self, plan) -> Option<Key>` on `Operation` that, when two
  active batches return equal keys, makes the worker prefer the other batch that turn
  (simple two-phase: skip conflicting, else round-robin). Not in scope here.

### 4. Undo of a batch with a compensation under way

Unchanged rules, verified against interleaving:

- The reservation still blocks `undo::check` from queueing a second compensation while
  one is reserved or running; the reservation is released in the compensation's final
  turn (when `end_batch` fires for it).
- "A running batch is never passed over": `compensate_top`'s skip loop reads the store,
  and a batch that is running but not complete has `complete == false`, so
  `did_nothing` is false and it is not passed over — same as today. What changes is only
  that "running" now means "partway through, with some ops recorded", which the summary
  already expresses.
- `in_window` counts begins, which are written at submit time — unaffected by execution
  order.
- One new subtlety: an *undo* of a large batch may itself interleave with other batches.
  Its inverses are built from the target's records at its first turn; the target is
  complete by then (reservation), so the inversion is identical to what a single-threaded
  worker would produce.

### 5. Store and records

- No format change. `OpRecord` already carries `batch_id` and `parent`; stores group by
  batch id (`JsonlStore` buckets by `file_of(batch_id)`, memory store by map). Interleaved
  appends are already exercised by nothing today but are structurally fine.
- `batches_rev` orders by begin-append order — unchanged; begins are still written at
  submit under the lock.
- Worker's store access stays under the mutex (`append` locks per record, as now). No
  batching of appends across batches — one record per turn step, which is the same
  granularity as today's per-op record.

### 6. Waiting and status

- `wait` / `wait_timeout` are untouched: they wait for `complete` on the given batch.
  `end_batch` still notifies `ended` after each batch's end. A partially-run batch is
  visible in `status` with its ops so far — already true today.
- The worker holding `&Shared` (not the sender) means the shutdown path is unchanged:
  drop all handles → queue closes → worker drains jobs then ends. A queued job beyond
  `max_running` is drained like any other; nothing is lost.

### 7. Crash / recovery semantics

A batch partway through when the process dies simply stops being complete; its recorded
ops stay, no `End`. That is the same crash story as today for a large batch, only more
frequent that some batches are partway. `undo::check`/`did_nothing` treat an incomplete
batch as running/not-nothing — same as today. No change needed; noted in docs.

## Testing

All in `crates/corundum-framework-journal/tests/run.rs`, using the existing gated `Wait`
op (an operation that blocks until released by the test):

1. **A large batch interleaves**: batch A with N gated ops; while A waits, submit batch B
   (ungated) and `wait_timeout(B, small)` — B completes while A is mid-flight.
2. **`max_running = 1` reproduces today**: same setup with the config set to 1 — B
   completes only after A.
3. **Bound respected**: `max_running = 2`; three gated batches — the third's first op
   runs only after one of the first two is released.
4. **Children stay on their batch's turn**: a batch whose op yields children — children
   interleave with the other batch's ops but never run "early" out of order within the
   batch.
5. **Compensation of a large batch**: undo while the target is mid-flight (reservation),
   release the target, the compensation runs and inverts exactly the done ops.
6. **Undo interleaves with a new batch**: after a big batch is done, `undo` it and
   submit a new small batch; both progress.
7. **`wait_timeout` on an interleaved batch**: unchanged semantics, spot-checked.

Deterministic gating (the `Wait` op with test-side channels), no sleeps.

## Decisions summary (unattended design pass)

- **Path**: architectural → spec only, no implementation in this change.
- **Scheduler**: in-worker round-robin (A) over a thread pool (B) and an op-level queue
  (C).
- **Bound**: `JournalConfig::max_running`, default 4, 0 taken as 1.
- **Ordering**: check-at-apply-time guard is the contract; no key-conflict tracking in
  step 1 (optional follow-up on `Operation`).
- **Compensations**: keep the queue-and-reserve mechanism; build inverses on first turn.
- **Store/records/format**: unchanged.

## Open questions for review

1. Is `max_running` the right knob name, or should it live under a nested
   `[journal]`-style config group if one ever grows? (Flat `JournalConfig` today.)
2. Default 4 vs 2: 4 matches the issue's "たとえば 4"; fine to drop to 2 if context
   contention worries more.
3. Should `overlap_key` follow-up be filed as its own issue now, or left as a doc note?
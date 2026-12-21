//! Updates: found and downloaded by a thread of the updater's own, applied only when the
//! app asks, after its `before_apply`.

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use corundum_framework_platform::package;
use corundum_framework_update::{PackageState, PackageStatus};
use semver::Version;

use crate::backend::{Applied, Backend, Found, Packager};
use crate::error::Error;
use crate::services::{self, ServiceDriver};
use crate::start::{self, PackageSpec};

/// Whether [`Updater::new`] has already logged that this process is not in a package, so
/// a development build that asks for an updater more than once does not log it again.
static NOT_PACKAGED_LOGGED: AtomicBool = AtomicBool::new(false);

/// Where a package's updates are published.
#[derive(Clone, Debug)]
pub enum Source {
    /// A GitHub repository's releases, by its URL: `https://github.com/owner/name`. The
    /// feed is the release's `<app_name>-latest.json`: the latest release's, or with
    /// `prerelease` the newest release's that has one.
    Github { repo: String, prerelease: bool },
    /// A feed of the app's own: the URL of its JSON.
    Http(String),
}

/// What happens once an update is applied, and who ends the process for it.
#[derive(Clone, Debug)]
pub enum After {
    /// Start the app again without arguments: the GUI. The caller ends the process.
    RestartApp,
    /// Start the app again with these arguments. The caller ends the process.
    RestartWith(Vec<OsString>),
    /// Exit; something else starts it again (a service manager), or nothing. The process
    /// exits in [`Updater::apply`]: a daemon or a command line has nothing to close.
    Exit,
}

/// A package's updates: one thread checks and downloads, the state is shared, and nothing
/// is applied until [`Updater::apply`]. Clones share the thread and the state; the thread
/// ends with the last clone.
#[derive(Clone)]
pub struct Updater {
    shared: Arc<Shared>,
}

type Listener = Arc<dyn Fn() + Send + Sync>;

struct Shared {
    spec: &'static PackageSpec,
    backend: Arc<dyn Backend>,
    /// The app's services, stopped before an apply and started again when it fails.
    services: Arc<dyn ServiceDriver>,
    current: Version,
    state: Mutex<State>,
    /// Signalled whenever the worker finishes a check, so a caller waiting on one check
    /// wakes when that check is answered — not when some earlier state happens to look
    /// settled.
    answered: Condvar,
    listeners: Mutex<Vec<Listener>>,
    /// The worker's requests, `None` until the first check. Dropping it with the last
    /// clone ends the worker.
    worker: Mutex<Option<Sender<Request>>>,
    /// Whether an apply runs: a status-bar badge and the update panel may both ask at
    /// once. It stays set once an update is handed over, as the process is ending.
    applying: AtomicBool,
    /// A fixture of [`Updater::for_tests`]: its state is what the test put there, and no
    /// worker is started for it.
    fixture: AtomicBool,
}

/// A test-owned guard for a backend whose checks block until released. The worker owns
/// only `GatedBackend`, so dropping this guard can release a blocked worker.
#[cfg(test)]
struct Gated {
    backend: Arc<GatedBackend>,
}

#[cfg(test)]
struct GatedBackend {
    state: Mutex<GatedState>,
    started: Condvar,
}

#[cfg(test)]
struct GatedState {
    permits: Vec<Sender<()>>,
    entered: usize,
    closed: bool,
    results: std::collections::VecDeque<Result<Option<Found>, Error>>,
}

#[cfg(test)]
impl Gated {
    fn new() -> Gated {
        Self::with_results(vec![])
    }

    fn with_results(results: Vec<Result<Option<Found>, Error>>) -> Gated {
        Gated {
            backend: Arc::new(GatedBackend {
                state: Mutex::new(GatedState {
                    permits: Vec::new(),
                    entered: 0,
                    closed: false,
                    results: results.into(),
                }),
                started: Condvar::new(),
            }),
        }
    }

    fn backend(&self) -> Arc<GatedBackend> {
        Arc::clone(&self.backend)
    }

    /// Consumes one announcement, whether the check entered before or after this call.
    fn wait_until_started(&self) {
        let mut state = lock(&self.backend.state);
        let deadline = Instant::now() + Duration::from_secs(5);
        while state.entered == 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "check did not start");
            state = self
                .backend
                .started
                .wait_timeout(state, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        state.entered -= 1;
    }

    fn release(&self) {
        let permit = lock(&self.backend.state)
            .permits
            .pop()
            .expect("no check under way");
        let _ = permit.send(());
    }

    /// Releases current checks and makes subsequent ones pass through as well.
    fn release_all(&self) {
        let mut state = lock(&self.backend.state);
        state.closed = true;
        for permit in state.permits.drain(..) {
            let _ = permit.send(());
        }
    }
}

#[cfg(test)]
impl Drop for Gated {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(test)]
impl Backend for GatedBackend {
    fn current(&self) -> Version {
        Version::new(1, 0, 0)
    }

    fn check(&self) -> Result<Option<Found>, Error> {
        let (tx, rx) = mpsc::channel();
        let mut state = lock(&self.state);
        let result = state.results.pop_front().unwrap_or(Ok(None));
        let closed = state.closed;
        if !closed {
            state.permits.push(tx);
        }
        state.entered += 1;
        self.started.notify_all();
        drop(state);
        if !closed {
            let _ = rx.recv();
        }
        result
    }

    fn download(&self, _info: &Found, _progress: &dyn Fn(u8)) -> Result<(), Error> {
        Ok(())
    }

    fn pending(&self) -> Option<Version> {
        None
    }

    fn apply(&self, _applied: Applied, _after: &After) -> Result<(), Error> {
        Ok(())
    }
}

/// The backend of [`Updater::for_tests`]: nothing to find, nothing to apply.
#[cfg(feature = "test-support")]
struct Inert;

#[cfg(feature = "test-support")]
impl Backend for Inert {
    fn current(&self) -> Version {
        Version::new(1, 0, 0)
    }

    fn check(&self) -> Result<Option<Found>, Error> {
        Ok(None)
    }

    fn download(&self, _info: &Found, _progress: &dyn Fn(u8)) -> Result<(), Error> {
        Ok(())
    }

    fn pending(&self) -> Option<Version> {
        None
    }

    fn apply(&self, _applied: Applied, _after: &After) -> Result<(), Error> {
        Ok(())
    }
}

struct State {
    state: PackageState,
    /// What `Ready` stands for.
    downloaded: Option<Found>,
    /// How many checks the worker has finished, counting the ones that answered with an
    /// error. A caller that asked for a check before it reached this number is still
    /// waiting for its own answer.
    checks: u64,
    /// The state the last answered check left, snapshotted with `checks` under this
    /// lock: the worker may already have moved on to the next check by the time a
    /// waiter wakes, and its answer is the one it gave, not the state after it.
    answered: PackageState,
}

enum Request {
    Check,
    Every(Duration),
}

impl Updater {
    /// `Error::NotPackaged` outside a package.
    ///
    /// Outside a package this logs at debug once and returns the error, so a caller that
    /// just wants an updater when there is one can ignore the error without logging it
    /// itself at every call.
    pub fn new(spec: &'static PackageSpec, source: Source) -> Result<Updater, Error> {
        // Told from the files first, as `start` does, so a development build never asks
        // the updater to find what is not there.
        if package::current().is_none() {
            if !NOT_PACKAGED_LOGGED.swap(true, Ordering::Relaxed) {
                tracing::debug!("not in a package: no updater");
            }
            return Err(Error::NotPackaged);
        }
        Ok(Updater::with_backend(
            spec,
            Arc::new(Packager::new(spec, source)?),
            services::driver(spec),
        ))
    }

    pub(crate) fn with_backend(
        spec: &'static PackageSpec,
        backend: Arc<dyn Backend>,
        services: Arc<dyn ServiceDriver>,
    ) -> Updater {
        Updater {
            shared: Arc::new(Shared {
                spec,
                services,
                current: backend.current(),
                backend,
                state: Mutex::new(State {
                    state: PackageState::Idle,
                    downloaded: None,
                    checks: 0,
                    answered: PackageState::Idle,
                }),
                answered: Condvar::new(),
                listeners: Mutex::new(Vec::new()),
                worker: Mutex::new(None),
                applying: AtomicBool::new(false),
                fixture: AtomicBool::new(false),
            }),
        }
    }

    /// An updater standing in `state`, over a backend that checks nothing and never applies:
    /// [`apply`](Self::apply) returns `Ok` without doing anything when `state` is `Ready`,
    /// and an error (nothing downloaded) otherwise. For a GUI's tests.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn for_tests(state: PackageState) -> Updater {
        static SPEC: PackageSpec = PackageSpec {
            app_name: "test",
            version: "1.0.0",
            update_pubkey: "",
            on_installed: None,
            on_uninstalling: None,
            before_apply: None,
            cli: None,
            services: crate::Services::NONE,
        };
        let updater = Updater::with_backend(&SPEC, Arc::new(Inert), Arc::new(()));
        let downloaded = match &state {
            PackageState::Ready { version } => Some(Found::version(version.clone())),
            _ => None,
        };
        *lock(&updater.shared.state) = State {
            answered: state.clone(),
            state,
            downloaded,
            checks: 0,
        };
        updater.shared.fixture.store(true, Ordering::SeqCst);
        updater
    }

    /// Called after every change of state: a GUI asks for a repaint here. Runs on the
    /// updater's thread, or on the thread calling `apply` when `before_apply` refuses.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        lock(&self.shared.listeners).push(Arc::new(f));
    }

    /// The running version and what the updater is doing. Never waits for a check.
    pub fn status(&self) -> PackageStatus {
        PackageStatus {
            current: Some(self.shared.current.clone()),
            state: lock(&self.shared.state).state.clone(),
        }
    }

    /// Look now (the Check button, `<app> update`), and download what is found.
    pub fn check_now(&self) {
        self.send(Request::Check);
    }

    /// The answer to a check asked for now: the state once the worker has taken the
    /// request and finished it, however long that takes.
    ///
    /// This is what separates *this* check's answer from the state a check before it left
    /// behind. A poll of [`status`](Self::status) cannot: a `Failed` from an earlier check
    /// already looks settled, so a command that polls it reports the older failure instead
    /// of the answer just produced (sapphire-framework #405).
    ///
    /// A check already under way when this is called counts as the one asked for: the
    /// worker answers it, and this returns its answer. That is the same check the caller
    /// would otherwise have waited for anyway.
    ///
    /// `timeout` bounds the wait; once it passes, the state as it stands is returned,
    /// whatever the worker has reached. On an [`Updater::for_tests`] fixture no worker is
    /// started and the state the test put there is returned at once.
    ///
    /// [`Updater::for_tests`]: Self::for_tests
    pub fn wait_for_check(&self, timeout: Duration) -> PackageStatus {
        self.wait_for_check_inner(timeout, || {})
    }

    fn wait_for_check_inner(&self, timeout: Duration, before_wait: impl FnOnce()) -> PackageStatus {
        let shared = &self.shared;
        if shared.fixture.load(Ordering::SeqCst) {
            return PackageStatus {
                current: Some(shared.current.clone()),
                state: lock(&shared.state).state.clone(),
            };
        }
        // The counter is read before the check is asked for. A check that finishes in
        // between is *this* call's answer, by the contract above: the worker raises the
        // counter under the state lock, and the lock is taken again to test the condition
        // before waiting, so an answer landing in between cannot be missed.
        let asked = lock(&shared.state).checks;
        let deadline = Instant::now().checked_add(timeout);
        // Always send: `state` alone cannot distinguish a quiet in-flight check from
        // an idle updater, and it can finish between the counter read and this send.
        // Skipping the request without a shared in-flight protocol could lose a check;
        // consequently joining an in-flight check can queue one extra network check.
        self.send(Request::Check);
        before_wait();
        // Wait for the check that answers next. It is this call's own check unless one was
        // already under way, in which case that one is answered first and counts.
        let mut state = lock(&shared.state);
        while state.checks == asked {
            state = if let Some(deadline) = deadline {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                shared
                    .answered
                    .wait_timeout(state, left)
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            } else {
                shared
                    .answered
                    .wait(state)
                    .unwrap_or_else(|e| e.into_inner())
            };
        }
        // The answer is the state the check left when it was answered, snapshotted with
        // the counter: the worker may have started the next check by the time this woke.
        let answer = if state.checks == asked {
            state.state.clone()
        } else {
            state.answered.clone()
        };
        PackageStatus {
            current: Some(shared.current.clone()),
            state: answer,
        }
    }

    /// Look at once and then every `every`, downloading what is found. A second call
    /// replaces the interval.
    pub fn run_in_background(&self, every: Duration) {
        self.send(Request::Every(every));
    }

    /// Runs `before_apply`, then installs the downloaded update: on macOS and Linux at once
    /// (the running process keeps its files), on Windows by a silent installer that waits
    /// for this process to end. For a restart, the app is started again once this process
    /// has ended.
    ///
    /// Who ends the process: for [`After::Exit`] this call exits it and returns only on an
    /// error. For [`After::RestartApp`] and [`After::RestartWith`] it returns `Ok`, and the
    /// caller must end the process, a GUI by closing its window so that what it saves on
    /// exit is saved: the installer (Windows) and the restart wait for it.
    ///
    /// Once this returns `Ok`, the update is handed over: if the app cancels the close (a
    /// "save your changes?" it answers with Cancel) or otherwise keeps running, a later
    /// call in this process fails with [`Error::Applying`].
    ///
    /// An error: nothing downloaded, an apply already running on another thread
    /// ([`Error::Applying`]), `before_apply` refused (nothing is applied, and a later call
    /// tries again), or the install failed.
    pub fn apply(&self, after: After) -> Result<(), Error> {
        let applying = self.shared.begin_apply()?;
        // Whatever the state shows: after a refused `before_apply` it is `Failed`, and the
        // update is still there to apply.
        let info = lock(&self.shared.state)
            .downloaded
            .clone()
            .ok_or_else(|| Error::Update("nothing downloaded".into()))?;
        self.shared.prepare()?;
        self.shared.apply(Applied::Downloaded(info), &after)?;
        applying.keep();
        Ok(())
    }

    /// For a GUI's start only, before its window opens: apply an update downloaded earlier
    /// and never applied, and start the app again; this call then exits the process itself,
    /// as there is no window to close. Looks at the downloaded packages only, never the
    /// network, so the start is not delayed. `Ok` when there is none, and on the start that
    /// follows an apply: an update that failed to apply would otherwise be tried at every
    /// start.
    ///
    /// Only the app's single GUI instance may call this: an app that can run two must
    /// prevent the second first (corundum-framework-platform's `instance`, or the gui
    /// crate's `WindowOptions::single_instance`), or the second applies under the first.
    pub fn apply_pending_at_start(&self) -> Result<(), Error> {
        if self.apply_pending(start::restarted())? {
            std::process::exit(0);
        }
        Ok(())
    }

    /// [`apply_pending_at_start`](Self::apply_pending_at_start) but the exit: whether an
    /// update was handed over.
    fn apply_pending(&self, restarted: bool) -> Result<bool, Error> {
        if restarted {
            return Ok(false);
        }
        match self.shared.backend.pending() {
            Some(pending) if pending > self.shared.current => {
                let applying = self.shared.begin_apply()?;
                self.shared.prepare()?;
                self.shared.apply(Applied::Pending, &After::RestartApp)?;
                applying.keep();
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Hands `request` to the worker, started on the first request.
    fn send(&self, request: Request) {
        let mut worker = lock(&self.shared.worker);
        let sender = worker.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let shared = Arc::downgrade(&self.shared);
            let backend = Arc::clone(&self.shared.backend);
            std::thread::Builder::new()
                .name("package-updater".into())
                .spawn(move || work(shared, backend, rx))
                .expect("could not start the updater's thread");
            tx
        });
        // The worker ends only once the sender is dropped, so it is listening.
        let _ = sender.send(request);
    }
}

/// An apply under way: dropped, it lets the next one run, unless [`keep`](Self::keep)
/// says the update was handed over.
struct ApplyGuard<'a>(Option<&'a AtomicBool>);

impl ApplyGuard<'_> {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for ApplyGuard<'_> {
    fn drop(&mut self) {
        if let Some(applying) = self.0 {
            applying.store(false, Ordering::SeqCst);
        }
    }
}

impl Shared {
    /// Marks an apply as running, or [`Error::Applying`] when one already is.
    fn begin_apply(&self) -> Result<ApplyGuard<'_>, Error> {
        self.applying
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| Error::Applying)?;
        Ok(ApplyGuard(Some(&self.applying)))
    }

    /// Runs the app's `before_apply`, then stops its running services; an error from
    /// either is the state and stops the update.
    fn prepare(&self) -> Result<(), Error> {
        let before_apply = self.spec.before_apply.unwrap_or(|| Ok(()));
        before_apply()
            .and_then(|()| self.services.stop_running())
            .map_err(|e| {
                self.set(PackageState::Failed { reason: e.clone() });
                Error::Prepare(e)
            })
    }

    /// Hands the update to the backend; when that fails, the services [`prepare`]
    /// stopped start again, as no restart will.
    ///
    /// [`prepare`]: Self::prepare
    fn apply(&self, applied: Applied, after: &After) -> Result<(), Error> {
        self.backend.apply(applied, after).inspect_err(|_| {
            self.services.restart_stopped();
        })
    }

    /// Sets the state and tells the listeners, if it changed.
    fn set(&self, new: PackageState) {
        {
            let mut state = lock(&self.state);
            if state.state == new {
                return;
            }
            state.state = new;
        }
        self.notify();
    }

    /// Records the terminal state and check answer atomically, before any listener can
    /// change the state (for example, by failing an apply).
    fn check_answered(&self, new: Option<PackageState>, downloaded: Option<Found>) {
        let changed = {
            let mut state = lock(&self.state);
            let mut changed = false;
            if let Some(new) = new {
                changed = state.state != new;
                state.state = new;
            }
            if let Some(downloaded) = downloaded {
                state.downloaded = Some(downloaded);
                // Preserve the notification for a newly downloaded update even if its
                // visible version did not change.
                changed = true;
            }
            state.checks += 1;
            state.answered = state.state.clone();
            changed
        };
        if changed {
            self.notify();
        }
        self.answered.notify_all();
    }

    fn notify(&self) {
        // Called without the lock, so a listener may register another.
        let listeners = lock(&self.listeners).clone();
        for listener in listeners {
            listener();
        }
    }

    /// One check, and the download of what it finds. Once an update is downloaded, later
    /// checks run quietly: the state stays `Ready` (what the badge and the button show)
    /// unless one finds a newer update and has downloaded it, and their errors are only
    /// logged. A refused `before_apply` left `Failed`: a check (a GUI's Retry) is `Ready`
    /// again for the update still downloaded.
    fn check(&self, backend: &dyn Backend) {
        let ready = {
            let state = lock(&self.state);
            match (&state.state, &state.downloaded) {
                (PackageState::Failed { .. }, Some(found)) => Some(found.version.clone()),
                _ => None,
            }
        };
        if let Some(version) = ready {
            self.set(PackageState::Ready { version });
        }
        let quiet = lock(&self.state).downloaded.is_some();
        let fail = |msg: String| {
            if quiet {
                tracing::warn!("update check failed, keeping the downloaded update: {msg}");
                self.check_answered(None, None);
            } else {
                self.check_answered(Some(PackageState::Failed { reason: msg }), None);
            }
        };
        if !quiet {
            self.set(PackageState::Checking);
        }
        let info = match backend.check() {
            Ok(Some(info)) => info,
            Ok(None) => {
                self.check_answered((!quiet).then_some(PackageState::UpToDate), None);
                return;
            }
            Err(e) => {
                fail(e.to_string());
                return;
            }
        };
        let version = info.version.clone();
        if !quiet {
            self.set(PackageState::Downloading { percent: 0 });
        }
        let progress = |percent: u8| {
            if !quiet {
                self.set(PackageState::Downloading { percent });
            }
        };
        match backend.download(&info, &progress) {
            Ok(()) => self.check_answered(Some(PackageState::Ready { version }), Some(info)),
            Err(e) => fail(e.to_string()),
        }
    }
}

/// The worker: a check per request, and one every interval once asked to. It holds the
/// state only while it works, so it ends when the last [`Updater`] is dropped.
fn work(shared: Weak<Shared>, backend: Arc<dyn Backend>, requests: Receiver<Request>) {
    let mut every: Option<Duration> = None;
    let mut next: Option<Instant> = None;
    loop {
        let request = match next {
            Some(at) => match requests.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(request) => request,
                Err(RecvTimeoutError::Timeout) => Request::Check,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match requests.recv() {
                Ok(request) => request,
                Err(_) => return,
            },
        };
        if let Request::Every(interval) = request {
            every = Some(interval);
        }
        let Some(shared) = shared.upgrade() else {
            return;
        };
        shared.check(&*backend);
        drop(shared);
        next = every.map(|every| Instant::now() + every);
    }
}

/// Locks `mutex`, through a panic elsewhere: the state is replaced whole, never left
/// half-written.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use corundum_framework_update::{PackageState, PackageStatus};
    use semver::Version;

    use super::*;
    use crate::backend::{Applied, Backend, Found};
    use crate::error::Error;
    use crate::services::ServiceDriver;
    use crate::start::PackageSpec;

    thread_local! {
        /// What ran on the thread that applies, in order: `before_apply` and the fake's
        /// `apply` both run on the caller's thread, so each test sees only its own.
        static APPLY_LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn log(entry: impl Into<String>) {
        APPLY_LOG.with(|l| l.borrow_mut().push(entry.into()));
    }

    fn apply_log() -> Vec<String> {
        APPLY_LOG.with(|l| l.borrow().clone())
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn info(version: &str) -> Found {
        Found::version(v(version))
    }

    fn spec(before_apply: Option<fn() -> Result<(), String>>) -> &'static PackageSpec {
        Box::leak(Box::new(PackageSpec {
            app_name: "updater-test",
            version: "1.0.0",
            update_pubkey: "",
            on_installed: None,
            on_uninstalling: None,
            before_apply,
            cli: None,
            services: crate::Services::NONE,
        }))
    }

    fn stopping() -> Result<(), String> {
        log("before_apply");
        Ok(())
    }

    fn failing_to_stop() -> Result<(), String> {
        log("before_apply");
        Err("stop failed".to_owned())
    }

    /// An update feed that answers checks from a list, downloads in three steps and records an
    /// apply instead of handing it over.
    struct Fake {
        current: Version,
        checks: Mutex<VecDeque<Result<Option<Found>, Error>>>,
        checked: AtomicUsize,
        pending: Option<Version>,
        /// Whether `apply` fails, after recording itself.
        fails_apply: std::sync::atomic::AtomicBool,
    }

    impl Fake {
        fn new(
            current: &str,
            checks: Vec<Result<Option<Found>, Error>>,
            pending: Option<&str>,
        ) -> Arc<Fake> {
            Arc::new(Fake {
                current: v(current),
                checks: Mutex::new(checks.into()),
                checked: AtomicUsize::new(0),
                pending: pending.map(v),
                fails_apply: std::sync::atomic::AtomicBool::new(false),
            })
        }
    }

    impl Backend for Fake {
        fn current(&self) -> Version {
            self.current.clone()
        }

        fn check(&self) -> Result<Option<Found>, Error> {
            self.checked.fetch_add(1, Ordering::SeqCst);
            self.checks.lock().unwrap().pop_front().unwrap_or(Ok(None))
        }

        fn download(&self, _info: &Found, progress: &dyn Fn(u8)) -> Result<(), Error> {
            for percent in [0, 50, 100] {
                progress(percent);
            }
            Ok(())
        }

        fn pending(&self) -> Option<Version> {
            self.pending.clone()
        }

        fn apply(&self, applied: Applied, after: &After) -> Result<(), Error> {
            let what = match applied {
                Applied::Downloaded(found) => found.version.to_string(),
                Applied::Pending => "pending".to_owned(),
            };
            log(format!("apply {what} {after:?}"));
            if self.fails_apply.load(Ordering::SeqCst) {
                return Err(Error::Update("apply failed".into()));
            }
            Ok(())
        }
    }

    /// Services that record their stop and restart in the apply log, and fail the stop
    /// when asked to.
    struct RecordedServices {
        fails_stop: bool,
    }

    impl ServiceDriver for RecordedServices {
        fn stop_running(&self) -> Result<(), String> {
            log("stop services");
            if self.fails_stop {
                return Err("demo could not be stopped".to_owned());
            }
            Ok(())
        }

        fn restart_stopped(&self) {
            log("restart services");
        }
    }

    fn updater(spec: &'static PackageSpec, fake: Arc<Fake>) -> Updater {
        Updater::with_backend(spec, fake, Arc::new(()))
    }

    fn updater_with_services(
        spec: &'static PackageSpec,
        fake: Arc<Fake>,
        fails_stop: bool,
    ) -> Updater {
        Updater::with_backend(spec, fake, Arc::new(RecordedServices { fails_stop }))
    }

    /// Polls the state until `done` holds, for 5 seconds at most.
    fn wait_for(updater: &Updater, done: impl Fn(&PackageState) -> bool) -> PackageStatus {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = updater.status();
            if done(&status.state) {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "still {:?} after 5 seconds",
                status.state
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_for_checks(updater: &Updater, count: u64) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut state = lock(&updater.shared.state);
        while state.checks < count {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "checks did not reach {count}");
            state = updater.shared.answered.wait_timeout(state, left).unwrap().0;
        }
    }

    fn settled(state: &PackageState) -> bool {
        matches!(
            state,
            PackageState::UpToDate | PackageState::Ready { .. } | PackageState::Failed { .. }
        )
    }

    #[test]
    fn a_found_update_is_downloaded_and_ready() {
        let updater = updater(
            spec(None),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
        );
        assert_eq!(
            updater.status(),
            PackageStatus {
                current: Some(v("1.0.0")),
                state: PackageState::Idle
            }
        );
        updater.check_now();
        let status = wait_for(&updater, settled);
        assert_eq!(
            status.state,
            PackageState::Ready {
                version: v("1.1.0")
            }
        );
        assert_eq!(status.current, Some(v("1.0.0")));
    }

    #[test]
    fn nothing_found_is_up_to_date() {
        let updater = updater(spec(None), Fake::new("1.0.0", vec![Ok(None)], None));
        updater.check_now();
        assert_eq!(wait_for(&updater, settled).state, PackageState::UpToDate);
    }

    #[test]
    fn a_check_error_is_failed_and_a_later_check_recovers() {
        let updater = updater(
            spec(None),
            Fake::new(
                "1.0.0",
                vec![Err(Error::Network("offline".into())), Ok(None)],
                None,
            ),
        );
        updater.check_now();
        let failed = wait_for(&updater, settled).state;
        assert!(
            matches!(&failed, PackageState::Failed { reason } if reason.contains("offline")),
            "{failed:?}"
        );
        updater.check_now();
        assert_eq!(
            wait_for(&updater, |s| *s == PackageState::UpToDate).state,
            PackageState::UpToDate
        );
    }

    /// #405: a `Failed` left by an earlier check must not be what a later command reports
    /// as its own answer. The first check fails; the second finds nothing.
    #[test]
    fn wait_for_check_reports_this_checks_answer_not_an_earlier_failure() {
        let gated = Gated::with_results(vec![Err(Error::Network("offline".into())), Ok(None)]);
        let updater = Updater::with_backend(spec(None), gated.backend(), Arc::new(()));
        updater.check_now();
        gated.wait_until_started();
        gated.release();
        wait_for_checks(&updater, 1);
        assert!(matches!(
            updater.status().state,
            PackageState::Failed { .. }
        ));

        let (tx, rx) = mpsc::channel();
        let waiter = {
            let updater = updater.clone();
            std::thread::spawn(move || {
                tx.send(updater.wait_for_check(Duration::from_secs(5)))
                    .unwrap()
            })
        };
        gated.wait_until_started();
        assert_eq!(updater.status().state, PackageState::Checking);
        assert!(
            rx.recv_timeout(Duration::from_millis(100)).is_err(),
            "returned a stale failure"
        );
        gated.release();
        let second = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        waiter.join().unwrap();
        assert_eq!(second.state, PackageState::UpToDate, "{second:?}");
    }

    /// A caller that asks while a check is already under way waits for that check's
    /// answer: the call does not return before the check has been let through.
    #[test]
    fn wait_for_check_joins_a_check_already_under_way() {
        let gated = Gated::new();
        let backend = gated.backend();
        let updater = Updater::with_backend(spec(None), backend, Arc::new(()));
        // The worker is inside the check and waiting to be let through.
        updater.check_now();
        gated.wait_until_started();

        // The waiter is started, and must not return while the check is held.
        let (tx, rx) = mpsc::channel();
        let waiter = {
            let updater = updater.clone();
            std::thread::spawn(move || {
                let status = updater.wait_for_check(Duration::from_secs(5));
                let _ = tx.send(status);
            })
        };
        assert!(
            rx.recv_timeout(Duration::from_millis(100)).is_err(),
            "the waiter returned before the check was let through"
        );

        gated.release();
        let status = rx.recv().unwrap();
        waiter.join().unwrap();
        assert_eq!(status.state, PackageState::UpToDate, "{status:?}");
        gated.release_all();
    }

    /// The timeout bounds the wait: with a check under way that does not answer, the
    /// state as it stands comes back rather than the call hanging.
    #[test]
    fn wait_for_check_gives_up_at_the_timeout() {
        let gated = Gated::new();
        let backend = gated.backend();
        let updater = Updater::with_backend(spec(None), backend, Arc::new(()));
        updater.check_now();
        // The worker is inside the check, so the state is `Checking` and stays so.
        gated.wait_until_started();

        let started = Instant::now();
        let status = updater.wait_for_check(Duration::from_millis(200));
        let waited = started.elapsed();
        assert_eq!(status.state, PackageState::Checking, "{status:?}");
        assert!(
            waited >= Duration::from_millis(200),
            "returned after {waited:?}, before the timeout"
        );
        gated.release_all();
    }

    /// The answer a waiter gets is the one the check gave, not the state the worker moved
    /// on to afterwards: the snapshot is taken with the counter, under the same lock.
    #[test]
    fn wait_for_check_reports_the_answer_not_the_next_checks_state() {
        let gated = Gated::new();
        let updater = Updater::with_backend(spec(None), gated.backend(), Arc::new(()));
        updater.check_now();
        gated.wait_until_started();

        // Pause the waiter after its request is queued but before it reads the answer.
        let (entered_tx, entered_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel();
        let waiter = {
            let updater = updater.clone();
            std::thread::spawn(move || {
                updater.wait_for_check_inner(Duration::from_secs(5), || {
                    entered_tx.send(()).unwrap();
                    resume_rx.recv().unwrap();
                })
            })
        };
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        gated.release();
        gated.wait_until_started();
        assert_eq!(updater.status().state, PackageState::Checking);
        resume_tx.send(()).unwrap();
        let status = waiter.join().unwrap();
        assert_eq!(status.state, PackageState::UpToDate, "{status:?}");
        gated.release();
    }

    #[test]
    fn check_answer_is_recorded_before_listener_can_fail_apply() {
        let updater = updater(
            spec(Some(failing_to_stop)),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
        );
        let weak = Arc::downgrade(&updater.shared);
        let (tx, rx) = mpsc::channel();
        updater.on_change(move || {
            let Some(shared) = weak.upgrade() else { return };
            let updater = Updater { shared };
            if matches!(updater.status().state, PackageState::Ready { .. }) {
                assert!(updater.apply(After::RestartApp).is_err());
                tx.send(()).unwrap();
            }
        });
        let result = updater.wait_for_check(Duration::from_secs(5));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            result.state,
            PackageState::Ready {
                version: v("1.1.0")
            }
        );
        assert!(matches!(
            updater.status().state,
            PackageState::Failed { .. }
        ));
    }

    #[test]
    fn extreme_timeout_does_not_panic() {
        let updater = updater(spec(None), Fake::new("1.0.0", vec![Ok(None)], None));
        assert_eq!(
            updater.wait_for_check(Duration::MAX).state,
            PackageState::UpToDate
        );
    }

    #[test]
    fn gated_counts_consecutive_early_entries() {
        let gated = Gated::new();
        for expected in 1..=2 {
            let backend = gated.backend();
            let worker = std::thread::spawn(move || backend.check());
            {
                let mut state = lock(&gated.backend.state);
                while state.entered == 0 {
                    state = gated.backend.started.wait(state).unwrap();
                }
                assert_eq!(state.entered, 1, "entry {expected}");
            }
            gated.wait_until_started();
            gated.release();
            worker.join().unwrap().unwrap();
        }
    }

    /// A fixture's state is what the test put there: no worker is started for it, and
    /// `wait_for_check` returns that state at once.
    #[test]
    #[cfg(feature = "test-support")]
    fn a_fixture_returns_its_state_without_starting_a_worker() {
        let updater = Updater::for_tests(PackageState::Failed {
            reason: "offline".into(),
        });
        let status = updater.wait_for_check(Duration::from_millis(50));
        assert_eq!(
            status.state,
            PackageState::Failed {
                reason: "offline".into()
            },
            "{status:?}"
        );
        // The fixture's worker was never started.
        assert!(updater.shared.worker.lock().unwrap().is_none());
    }

    #[test]
    fn apply_runs_before_apply_first() {
        let updater = updater(
            spec(Some(stopping)),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
        );
        updater.check_now();
        wait_for(&updater, settled);
        updater.apply(After::RestartApp).unwrap();
        assert_eq!(apply_log(), ["before_apply", "apply 1.1.0 RestartApp"]);
    }

    #[test]
    fn apply_stops_services_after_before_apply() {
        let updater = updater_with_services(
            spec(Some(stopping)),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
            false,
        );
        updater.check_now();
        wait_for(&updater, settled);
        updater.apply(After::RestartApp).unwrap();
        assert_eq!(
            apply_log(),
            ["before_apply", "stop services", "apply 1.1.0 RestartApp"]
        );
    }

    #[test]
    fn a_failed_apply_starts_the_stopped_services_again() {
        let fake = Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], Some("1.1.0"));
        fake.fails_apply.store(true, Ordering::SeqCst);
        let updater = updater_with_services(spec(Some(stopping)), fake, false);
        updater.check_now();
        wait_for(&updater, settled);
        let err = updater.apply(After::RestartApp).unwrap_err();
        assert!(matches!(err, Error::Update(_)), "{err:?}");
        let err = updater.apply_pending(false).unwrap_err();
        assert!(matches!(err, Error::Update(_)), "{err:?}");
        let once = [
            "before_apply",
            "stop services",
            "apply 1.1.0 RestartApp",
            "restart services",
        ];
        let pending = [
            "before_apply",
            "stop services",
            "apply pending RestartApp",
            "restart services",
        ];
        assert_eq!(apply_log(), [once, pending].concat());
    }

    #[test]
    fn a_failed_stop_applies_nothing() {
        let updater = updater_with_services(
            spec(Some(stopping)),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
            true,
        );
        updater.check_now();
        wait_for(&updater, settled);
        let err = updater.apply(After::Exit).unwrap_err();
        assert!(
            matches!(err, Error::Prepare(ref m) if m == "demo could not be stopped"),
            "{err:?}"
        );
        assert_eq!(apply_log(), ["before_apply", "stop services"]);
        assert_eq!(
            updater.status().state,
            PackageState::Failed {
                reason: "demo could not be stopped".to_owned()
            }
        );
    }

    #[test]
    fn a_second_apply_while_one_runs_is_refused() {
        static UPDATER: std::sync::OnceLock<Updater> = std::sync::OnceLock::new();
        /// Asks for an apply again while the first is still in `before_apply`: the badge
        /// and the panel, clicked together.
        fn applying_again() -> Result<(), String> {
            let again = UPDATER.get().unwrap().apply(After::RestartApp);
            log(format!("again {again:?}"));
            Ok(())
        }
        let updater = updater(
            spec(Some(applying_again)),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
        );
        UPDATER.set(updater.clone()).ok().unwrap();
        updater.check_now();
        wait_for(&updater, settled);
        updater.apply(After::RestartApp).unwrap();
        assert_eq!(
            apply_log(),
            ["again Err(Applying)", "apply 1.1.0 RestartApp"]
        );
        // Handed over: the process is ending, and nothing applies again.
        assert!(matches!(
            updater.apply(After::RestartApp),
            Err(Error::Applying)
        ));
    }

    #[test]
    fn a_failing_before_apply_applies_nothing() {
        let updater = updater(
            spec(Some(failing_to_stop)),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
        );
        updater.check_now();
        wait_for(&updater, settled);
        let err = updater.apply(After::Exit).unwrap_err();
        assert!(
            matches!(err, Error::Prepare(ref m) if m == "stop failed"),
            "{err:?}"
        );
        assert_eq!(apply_log(), ["before_apply"]);
        assert_eq!(
            updater.status().state,
            PackageState::Failed {
                reason: "stop failed".to_owned()
            }
        );
    }

    #[test]
    fn apply_without_a_download_is_an_error() {
        let updater = updater(spec(Some(stopping)), Fake::new("1.0.0", vec![], None));
        let err = updater.apply(After::RestartApp).unwrap_err();
        assert!(
            matches!(err, Error::Update(ref m) if m == "nothing downloaded"),
            "{err:?}"
        );
        assert!(apply_log().is_empty());
    }

    #[test]
    fn a_pending_update_newer_than_current_is_applied_at_start() {
        let updater = updater(
            spec(Some(stopping)),
            Fake::new("1.0.0", vec![], Some("1.1.0")),
        );
        assert!(updater.apply_pending(false).unwrap());
        assert_eq!(apply_log(), ["before_apply", "apply pending RestartApp"]);
    }

    #[test]
    fn a_pending_package_not_newer_is_left_alone() {
        for pending in [Some("1.0.0"), Some("0.9.0"), None] {
            let updater = updater(spec(Some(stopping)), Fake::new("1.0.0", vec![], pending));
            assert!(!updater.apply_pending(false).unwrap());
        }
        assert!(apply_log().is_empty());
    }

    #[test]
    fn the_start_after_an_apply_applies_no_pending_package() {
        let updater = updater(
            spec(Some(stopping)),
            Fake::new("1.0.0", vec![], Some("1.1.0")),
        );
        assert!(!updater.apply_pending(true).unwrap());
        assert!(apply_log().is_empty());
    }

    #[test]
    fn on_change_is_called_on_every_state_change() {
        let updater = updater(
            spec(None),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
        );
        let first = Arc::new(AtomicUsize::new(0));
        let second = Arc::new(AtomicUsize::new(0));
        for counter in [&first, &second] {
            let counter = Arc::clone(counter);
            updater.on_change(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            });
        }
        updater.check_now();
        wait_for(&updater, settled);
        // Checking, Downloading at 0, 50 and 100, Ready. The callbacks run after the state
        // is set, so wait for the last one too.
        let deadline = Instant::now() + Duration::from_secs(5);
        while second.load(Ordering::SeqCst) < 5 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(first.load(Ordering::SeqCst), 5);
        assert_eq!(second.load(Ordering::SeqCst), 5);
    }

    #[test]
    fn a_failing_check_after_a_download_keeps_it_ready() {
        let fake = Fake::new(
            "1.0.0",
            vec![
                Ok(Some(info("1.1.0"))),
                Err(Error::Network("offline".into())),
            ],
            None,
        );
        let updater = updater(spec(Some(stopping)), Arc::clone(&fake));
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&changes);
        updater.on_change(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        updater.check_now();
        wait_for(&updater, settled);
        // A check that fails, then one that finds nothing. Both run quietly, so neither
        // moves the state and neither tells a listener; wait for the worker to have run
        // them both before counting.
        updater.check_now();
        updater.check_now();
        wait_for_checks(&updater, 3);
        assert_eq!(
            updater.status().state,
            PackageState::Ready {
                version: v("1.1.0")
            }
        );
        // Checking, Downloading at 0, 50 and 100, Ready — and nothing for the two later
        // checks, which leave the state as it is.
        assert_eq!(changes.load(Ordering::SeqCst), 5);
        updater.apply(After::RestartApp).unwrap();
        assert_eq!(apply_log(), ["before_apply", "apply 1.1.0 RestartApp"]);
    }

    #[test]
    fn apply_is_retried_after_a_failing_before_apply() {
        static REFUSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
        fn refusing_once() -> Result<(), String> {
            log("before_apply");
            if REFUSE.swap(false, Ordering::SeqCst) {
                Err("stop failed".to_owned())
            } else {
                Ok(())
            }
        }
        let updater = updater(
            spec(Some(refusing_once)),
            Fake::new("1.0.0", vec![Ok(Some(info("1.1.0")))], None),
        );
        updater.check_now();
        wait_for(&updater, settled);
        let err = updater.apply(After::Exit).unwrap_err();
        assert!(matches!(err, Error::Prepare(_)), "{err:?}");
        assert_eq!(
            updater.status().state,
            PackageState::Failed {
                reason: "stop failed".to_owned()
            }
        );
        updater.apply(After::Exit).unwrap();
        assert_eq!(
            apply_log(),
            ["before_apply", "before_apply", "apply 1.1.0 Exit"]
        );
    }

    #[test]
    fn a_check_after_a_refused_before_apply_is_ready_again() {
        let fake = Fake::new(
            "1.0.0",
            vec![
                Ok(Some(info("1.1.0"))),
                Err(Error::Network("offline".into())),
            ],
            None,
        );
        let updater = updater(spec(Some(failing_to_stop)), Arc::clone(&fake));
        updater.check_now();
        wait_for(&updater, settled);
        updater.apply(After::RestartApp).unwrap_err();
        assert_eq!(
            updater.status().state,
            PackageState::Failed {
                reason: "stop failed".to_owned()
            }
        );
        // The GUI's Retry: a check, which fails here, and the update is still downloaded.
        updater.check_now();
        let status = wait_for(&updater, |s| matches!(s, PackageState::Ready { .. }));
        assert_eq!(
            status.state,
            PackageState::Ready {
                version: v("1.1.0")
            }
        );
    }

    #[test]
    fn run_in_background_checks_at_once_and_stops_with_the_last_updater() {
        let fake = Fake::new("1.0.0", vec![Ok(None)], None);
        let updater = updater(spec(None), Arc::clone(&fake));
        updater.run_in_background(Duration::from_secs(3600));
        assert_eq!(wait_for(&updater, settled).state, PackageState::UpToDate);
        let clone = updater.clone();
        drop(updater);
        drop(clone);
        // The worker holds the fake through the updater only: once it ends, the test holds
        // the last reference.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Arc::strong_count(&fake) > 1 {
            assert!(Instant::now() < deadline, "the worker outlived the updater");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

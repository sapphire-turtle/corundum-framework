//! The playback engine: a synchronous state machine between the queue, the decoder's
//! feed and the sound device. The player thread calls `handle` and `pump`.

use std::fmt::Debug;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::OutputConfig;

/// A track gets this many ms of play before "previous" restarts it rather than going back.
pub const RESTART_AFTER_MS: u64 = 3_000;
/// Tracks in a row that cannot be played before playback stops.
pub const MAX_SKIPS: u32 = 3;
/// How long a pause may hold the device before the engine lets it go. A paused player that
/// keeps the device open keeps its callback running and stays in the OS mixer; after this
/// long it is released, and `play` reopens it from where the pause left off.
pub const RELEASE_AFTER_PAUSE_MS: u64 = 120_000;

/// What the queue holds: whatever the opener can open.
pub trait QueueItem: Clone + PartialEq + Debug + Send + 'static {
    /// What an error names the track by.
    fn title(&self) -> String;
    /// The tag's length, used until the decoder knows it.
    fn duration_ms(&self) -> Option<u64> {
        None
    }
}

impl QueueItem for PathBuf {
    fn title(&self) -> String {
        self.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub enum Command<T> {
    Replace {
        items: Vec<T>,
        start: usize,
    },
    PlayNext(Vec<T>),
    Append(Vec<T>),
    Remove(usize),
    Move {
        from: usize,
        to: usize,
    },
    Jump(usize),
    Play,
    Pause,
    Toggle,
    /// To this many ms into the track.
    Seek(u64),
    Next,
    Previous,
    /// Clamped to 0.0..=1.0.
    SetVolume(f32),
    Stop,
    /// Stops, empties the queue, clears the error and has the opener forget every track.
    Reset,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Stopped,
    Playing,
    Paused,
    Buffering,
    Preparing,
}

#[derive(Clone, PartialEq, Debug)]
pub enum PlayerError {
    /// The track could not be played; it was skipped.
    Unplayable { title: String, reason: String },
    /// The source could not be reached, or a fetch stalled; playback paused.
    Network(String),
    /// The source refused access (a bad or expired credential); playback paused.
    Unauthorized,
    /// The audio device failed and could not be reopened; playback paused.
    Output(String),
    /// `MAX_SKIPS` tracks in a row could not be played; playback stopped.
    TooManyFailures,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PlayerState<T> {
    pub queue: Vec<T>,
    pub current: Option<usize>,
    pub status: Status,
    pub position_ms: u64,
    /// The track's length: the decoder's, else the tag's.
    pub duration_ms: Option<u64>,
    pub volume: f32,
    pub error: Option<PlayerError>,
}

pub trait AudioOutput: Send {
    fn config(&self) -> OutputConfig;
    /// Free room in the device's buffer, in frames.
    fn writable(&self) -> usize;
    /// Interleaved samples in `config().channels`, at most `writable()` frames.
    fn write(&mut self, samples: &[f32]);
    /// Frames the device has played since it was opened.
    fn played(&self) -> u64;
    fn set_paused(&mut self, paused: bool);
    /// Drops what is buffered and not yet played.
    fn clear(&mut self);
    /// Set once the device is gone (unplugged, say).
    fn failed(&self) -> Option<String>;
}

pub trait OutputFactory: Send {
    fn open(&mut self) -> Result<Box<dyn AudioOutput>, String>;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wait {
    Buffering,
    Preparing,
}

#[derive(Clone, PartialEq, Debug)]
pub enum TrackError {
    Unplayable(String),
    Network(String),
    Unauthorized,
}

#[derive(Clone, PartialEq, Debug)]
pub enum FeedEvent {
    Pcm(Vec<f32>),
    Waiting(Wait),
    End,
    Failed(TrackError),
}

/// One track being decoded, already in the output's format. Never blocks.
pub trait Feed: Send {
    fn poll(&mut self) -> FeedEvent;
    /// The decoder's length, once known.
    fn duration_ms(&self) -> Option<u64>;
}

pub trait Opener<T>: Send {
    /// Opens `entry` from `at_ms`, converting to `target`. A seek is a new `open` of the
    /// same entry: the opener keeps what it fetched.
    fn open(&mut self, entry: &T, at_ms: u64, target: OutputConfig) -> Box<dyn Feed>;
    /// The track after the current one, to fetch once the current one is fetched.
    fn preload(&mut self, next: Option<&T>);
    /// Forgets every track: stops fetching and deletes the temporary files.
    fn clear(&mut self);
}

/// How soon `pump` wants to be called again while there is something to follow.
const TICK: Duration = Duration::from_millis(10);
/// Feed events one `pump` takes at most, so a fast feed cannot hold the thread.
const MAX_POLLS_PER_PUMP: usize = 64;
/// How long a pause may hold the device, as a duration.
const PAUSE_RELEASE: Duration = Duration::from_millis(RELEASE_AFTER_PAUSE_MS);

pub struct Engine<T: QueueItem> {
    opener: Box<dyn Opener<T>>,
    outputs: Box<dyn OutputFactory>,
    output: Option<Box<dyn AudioOutput>>,
    feed: Option<Box<dyn Feed>>,
    state: PlayerState<T>,
    /// Tracks in a row that could not be played.
    skips: u32,
    /// Where the current feed was opened, in ms.
    base_ms: u64,
    /// `output.played()` when it was opened, and the frames written since.
    played_base: u64,
    written: u64,
    /// PCM the device had no room for yet.
    pending: Vec<f32>,
    /// The feed is at its end; the device is playing out what was written.
    ended: bool,
    /// The device was reopened and has not played since: another loss pauses.
    reopened: bool,
    /// The decoder's length of the current track, once it is known.
    known_duration: Option<u64>,
    /// The id the opener was last told to preload.
    preloaded: Option<(usize, T)>,
    /// When the player went quiet, if it has: `None` while playing, else the instant of the
    /// last change. `pump` releases the device once `RELEASE_AFTER_PAUSE_MS` has passed.
    quiet_since: Option<Instant>,
    /// How long a pause may hold the device. `RELEASE_AFTER_PAUSE_MS`, except in a test.
    pause_release: Duration,
}

impl<T: QueueItem> Engine<T> {
    pub fn new(opener: Box<dyn Opener<T>>, outputs: Box<dyn OutputFactory>) -> Engine<T> {
        Engine {
            opener,
            outputs,
            output: None,
            feed: None,
            state: PlayerState {
                queue: Vec::new(),
                current: None,
                status: Status::Stopped,
                position_ms: 0,
                duration_ms: None,
                volume: 1.0,
                error: None,
            },
            skips: 0,
            base_ms: 0,
            played_base: 0,
            written: 0,
            pending: Vec::new(),
            ended: false,
            reopened: false,
            known_duration: None,
            preloaded: None,
            quiet_since: None,
            pause_release: PAUSE_RELEASE,
        }
    }

    pub fn state(&self) -> &PlayerState<T> {
        &self.state
    }

    /// How long a pause may hold the device before it is released. Tests set this short.
    pub fn set_pause_release(&mut self, d: Duration) {
        self.pause_release = d;
    }

    pub fn handle(&mut self, command: Command<T>) {
        match command {
            Command::Replace { items, start } => self.replace(items, start),
            Command::PlayNext(items) => {
                let at = self.state.current.map_or(0, |c| c + 1);
                self.insert(at, items);
            }
            Command::Append(items) => {
                let at = self.state.queue.len();
                self.insert(at, items);
            }
            Command::Remove(i) => self.remove(i),
            Command::Move { from, to } => self.move_entry(from, to),
            Command::Jump(i) => {
                if i < self.state.queue.len() {
                    self.skips = 0;
                    self.open_track(i, false);
                }
            }
            Command::Play => self.play(),
            Command::Pause => self.pause(),
            Command::Toggle => match self.state.status {
                Status::Stopped | Status::Paused => self.play(),
                _ => self.pause(),
            },
            Command::Seek(ms) => self.seek(ms),
            Command::Next => self.next(),
            Command::Previous => self.previous(),
            Command::SetVolume(v) => {
                if !v.is_nan() {
                    self.state.volume = v.clamp(0.0, 1.0);
                }
            }
            Command::Stop => {
                self.skips = 0;
                self.halt();
            }
            Command::Reset => {
                self.skips = 0;
                self.state.queue.clear();
                self.state.current = None;
                self.known_duration = None;
                self.halt();
                self.state.error = None;
                self.opener.clear();
                self.preloaded = None;
            }
        }
        self.sync_preload();
        self.refresh();
    }

    /// Moves PCM from the feed to the output and follows the track's end. Returns how soon
    /// it wants to be called again: ~10 ms while playing or waiting, `None` when idle.
    pub fn pump(&mut self) -> Option<Duration> {
        if !self.is_active() {
            return self.idle_pump();
        }
        let before = self.written;
        if let Some(why) = self.output.as_ref().and_then(|o| o.failed()) {
            self.lose_device(why);
        } else if self.ended {
            self.follow_end();
        } else {
            self.feed_output();
        }
        self.sync_preload();
        self.refresh();
        if self.written != before {
            self.quiet_since = None;
        }
        self.is_active().then_some(TICK)
    }

    /// The pump of a player that is not playing: nothing to feed, but a pause that has run
    /// long enough should let the device go. Returns when to be called again — once more
    /// before the pause is old enough, then nothing, since a command wakes the loop.
    ///
    /// The timer is read only while a device is held: a player with no device has nothing
    /// left to release, so it is not worth waking the loop for it.
    fn idle_pump(&mut self) -> Option<Duration> {
        let since = self.quiet_since.get_or_insert_with(Instant::now);
        self.output.as_ref()?;
        let left = self.pause_release.saturating_sub(since.elapsed());
        if left.is_zero() {
            tracing::debug!("the pause ran past {RELEASE_AFTER_PAUSE_MS} ms: releasing the device");
            self.release_output();
            return None;
        }
        Some(left)
    }

    fn is_active(&self) -> bool {
        matches!(
            self.state.status,
            Status::Playing | Status::Buffering | Status::Preparing
        )
    }

    // The feed, the device and the position.

    fn feed_output(&mut self) {
        // Chunks are small: take as many as the device has room for, up to a bound.
        for _ in 0..MAX_POLLS_PER_PUMP {
            if !self.pending.is_empty() {
                self.write_pending();
                if !self.pending.is_empty() {
                    return;
                }
            }
            let (Some(feed), Some(output)) = (self.feed.as_mut(), self.output.as_ref()) else {
                return;
            };
            if output.writable() == 0 {
                return;
            }
            match feed.poll() {
                FeedEvent::Pcm(samples) => {
                    if samples.is_empty() {
                        return;
                    }
                    self.skips = 0;
                    self.reopened = false;
                    self.state.status = Status::Playing;
                    let volume = self.state.volume;
                    self.pending = samples.into_iter().map(|s| s * volume).collect();
                    self.write_pending();
                }
                FeedEvent::Waiting(Wait::Buffering) => {
                    self.state.status = Status::Buffering;
                    return;
                }
                FeedEvent::Waiting(Wait::Preparing) => {
                    self.state.status = Status::Preparing;
                    return;
                }
                FeedEvent::End => {
                    self.ended = true;
                    return;
                }
                FeedEvent::Failed(TrackError::Unplayable(reason)) => {
                    self.unplayable(reason);
                    return;
                }
                FeedEvent::Failed(TrackError::Network(e)) => {
                    self.pause_with(PlayerError::Network(e));
                    return;
                }
                FeedEvent::Failed(TrackError::Unauthorized) => {
                    self.pause_with(PlayerError::Unauthorized);
                    return;
                }
            }
        }
    }

    fn write_pending(&mut self) {
        let Some(output) = self.output.as_mut() else {
            return;
        };
        let channels = usize::from(output.config().channels.max(1));
        let room = output.writable() * channels;
        let n = room.min(self.pending.len());
        if n == 0 {
            return;
        }
        output.write(&self.pending[..n]);
        self.written += (n / channels) as u64;
        self.pending.drain(..n);
    }

    /// The feed is done: once the device has played what it was given, the next track.
    fn follow_end(&mut self) {
        if !self.pending.is_empty() {
            self.write_pending();
            return;
        }
        let Some(output) = self.output.as_ref() else {
            return;
        };
        if output.played() < self.played_base + self.written {
            return;
        }
        self.advance();
    }

    /// The track is over or unplayable: the next one, or a stop at the last one's head.
    fn advance(&mut self) {
        match self.state.current {
            Some(c) if c + 1 < self.state.queue.len() => self.open_track(c + 1, false),
            _ => self.halt(),
        }
    }

    fn unplayable(&mut self, reason: String) {
        self.skips += 1;
        let title = self
            .state
            .current
            .and_then(|c| self.state.queue.get(c))
            .map(|e| e.title())
            .unwrap_or_default();
        if self.skips >= MAX_SKIPS {
            self.halt();
            self.state.error = Some(PlayerError::TooManyFailures);
        } else {
            self.advance();
            self.state.error = Some(PlayerError::Unplayable { title, reason });
        }
    }

    /// Pauses where the track is, to be reopened from there by `Play`.
    fn pause_with(&mut self, error: PlayerError) {
        let at = self.position();
        self.drop_feed();
        if let Some(output) = self.output.as_mut() {
            output.clear();
            output.set_paused(true);
        }
        self.base_ms = at;
        self.quiet_since = Some(Instant::now());
        self.state.status = Status::Paused;
        self.state.error = Some(error);
    }

    /// The device is gone: reopen it once and carry on from the same place.
    fn lose_device(&mut self, why: String) {
        tracing::warn!("the audio device failed: {why}");
        if self.reopened {
            self.pause_with(PlayerError::Output(why));
            self.output = None;
            return;
        }
        let at = self.position();
        self.output = None;
        self.reopened = true;
        self.start(at, false);
    }

    /// Where the current track is, in ms.
    fn position(&self) -> u64 {
        match (&self.feed, &self.output) {
            (Some(_), Some(output)) => {
                let rate = u64::from(output.config().sample_rate.max(1));
                let frames = output.played().saturating_sub(self.played_base);
                self.base_ms + frames * 1000 / rate
            }
            _ => self.base_ms,
        }
    }

    fn refresh(&mut self) {
        if let Some(d) = self.feed.as_ref().and_then(|f| f.duration_ms()) {
            self.known_duration = Some(d);
        }
        self.state.duration_ms = self.known_duration.or_else(|| {
            self.state
                .current
                .and_then(|c| self.state.queue.get(c))
                .and_then(|e| e.duration_ms())
        });
        self.state.position_ms = self.position();
    }

    fn sync_preload(&mut self) {
        let next = self.state.current.and_then(|c| self.state.queue.get(c + 1));
        // Keyed on the position too: `[a, b, b]` moving on has the same next id.
        let key = self.state.current.zip(next).map(|(c, e)| (c, e.clone()));
        if key != self.preloaded {
            self.opener.preload(next);
            self.preloaded = key;
        }
    }

    // Opening and stopping tracks.

    fn drop_feed(&mut self) {
        self.feed = None;
        self.ended = false;
        self.pending.clear();
        self.written = 0;
    }

    /// Lets the device go. A stopped player holds no buffer, so the machine is woken less
    /// often and the OS mixer stops showing an app that is playing nothing. `start` opens
    /// the device again and re-bases `played_base` on it.
    ///
    /// Zeroing `played_base` here is not load-bearing — `position()` reads it only while a
    /// device is held — but it keeps the field meaning "frames played by the device I hold"
    /// rather than a stale count from one that is gone.
    fn release_output(&mut self) {
        self.output = None;
        self.played_base = 0;
    }

    /// Makes `index` the current track and plays it from its head.
    fn open_track(&mut self, index: usize, paused: bool) {
        self.state.current = Some(index);
        self.known_duration = None;
        self.state.error = None;
        self.start(0, paused);
    }

    /// Opens the current track at `at_ms`; `paused` leaves the device silent.
    fn start(&mut self, at_ms: u64, paused: bool) {
        self.drop_feed();
        self.base_ms = at_ms;
        let Some(entry) = self
            .state
            .current
            .and_then(|c| self.state.queue.get(c))
            .cloned()
        else {
            self.state.status = Status::Stopped;
            return;
        };
        if self.output.is_none() {
            match self.outputs.open() {
                Ok(output) => self.output = Some(output),
                Err(e) => {
                    self.state.status = Status::Paused;
                    self.state.error = Some(PlayerError::Output(e));
                    return;
                }
            }
        }
        let Some(output) = self.output.as_mut() else {
            return;
        };
        output.clear();
        output.set_paused(paused);
        self.played_base = output.played();
        self.written = 0;
        self.quiet_since = None;
        self.feed = Some(self.opener.open(&entry, at_ms, output.config()));
        self.state.status = if paused {
            Status::Paused
        } else {
            Status::Playing
        };
    }

    /// Stops at the head of the current track. The queue stays, and the device goes.
    fn halt(&mut self) {
        self.drop_feed();
        self.release_output();
        self.quiet_since = None;
        self.base_ms = 0;
        self.state.status = Status::Stopped;
    }

    // Commands.

    fn play(&mut self) {
        self.skips = 0;
        self.state.error = None;
        if self.state.current.is_none() {
            return;
        }
        match self.state.status {
            Status::Playing | Status::Buffering | Status::Preparing => {}
            // A pause long enough to have released the device has dropped its feed too, so
            // this arm is only reached while the device is still held.
            Status::Paused if self.feed.is_some() && self.output.is_some() => {
                if let Some(output) = self.output.as_mut() {
                    output.set_paused(false);
                }
                self.state.status = Status::Playing;
            }
            Status::Paused | Status::Stopped => {
                let at = self.base_ms;
                self.start(at, false);
            }
        }
    }

    fn pause(&mut self) {
        if !self.is_active() {
            return;
        }
        if let Some(output) = self.output.as_mut() {
            output.set_paused(true);
        }
        self.quiet_since = Some(Instant::now());
        self.state.status = Status::Paused;
    }

    fn seek(&mut self, ms: u64) {
        if self.state.current.is_none() {
            return;
        }
        self.refresh();
        let ms = self.state.duration_ms.map_or(ms, |d| ms.min(d));
        if self.state.status == Status::Stopped {
            self.base_ms = ms;
        } else {
            let paused = self.state.status == Status::Paused;
            self.start(ms, paused);
        }
    }

    fn next(&mut self) {
        let Some(c) = self.state.current else {
            return;
        };
        self.skips = 0;
        if c + 1 < self.state.queue.len() {
            self.go_to(c + 1);
        } else if self.state.status == Status::Stopped {
            self.base_ms = 0;
        } else {
            self.halt();
        }
    }

    fn previous(&mut self) {
        let Some(c) = self.state.current else {
            return;
        };
        self.skips = 0;
        if self.position() > RESTART_AFTER_MS || c == 0 {
            if self.state.status == Status::Stopped {
                self.base_ms = 0;
            } else {
                let paused = self.state.status == Status::Paused;
                self.start(0, paused);
            }
        } else {
            self.go_to(c - 1);
        }
    }

    /// Makes `index` current, keeping the play state: a stopped player stays stopped, and
    /// stays without a device.
    fn go_to(&mut self, index: usize) {
        match self.state.status {
            Status::Stopped => {
                self.state.current = Some(index);
                self.known_duration = None;
                self.base_ms = 0;
            }
            status => self.open_track(index, status == Status::Paused),
        }
    }

    fn replace(&mut self, items: Vec<T>, start: usize) {
        self.skips = 0;
        self.state.queue = items;
        if self.state.queue.is_empty() {
            self.state.current = None;
            self.known_duration = None;
            self.halt();
            return;
        }
        let start = if start < self.state.queue.len() {
            start
        } else {
            0
        };
        self.open_track(start, false);
    }

    fn insert(&mut self, at: usize, items: Vec<T>) {
        if items.is_empty() {
            return;
        }
        let was_empty = self.state.queue.is_empty();
        let at = at.min(self.state.queue.len());
        self.state.queue.splice(at..at, items);
        if was_empty {
            // Something to play: `Play` starts it.
            self.state.current = Some(0);
            self.known_duration = None;
            self.base_ms = 0;
        }
    }

    fn remove(&mut self, i: usize) {
        if i >= self.state.queue.len() {
            return;
        }
        self.state.queue.remove(i);
        let Some(c) = self.state.current else {
            return;
        };
        if i < c {
            self.state.current = Some(c - 1);
        } else if i == c {
            let status = self.state.status;
            if self.state.queue.is_empty() {
                self.state.current = None;
                self.known_duration = None;
                self.halt();
            } else if c < self.state.queue.len() {
                // The next track slid into the removed one's place.
                match status {
                    Status::Stopped => self.go_to(c),
                    _ => self.open_track(c, status == Status::Paused),
                }
            } else {
                self.state.current = Some(c - 1);
                self.known_duration = None;
                self.halt();
            }
        }
    }

    fn move_entry(&mut self, from: usize, to: usize) {
        let len = self.state.queue.len();
        if from >= len || len == 0 {
            return;
        }
        let to = to.min(len - 1);
        let entry = self.state.queue.remove(from);
        self.state.queue.insert(to, entry);
        if let Some(c) = self.state.current {
            self.state.current = Some(if from == c {
                to
            } else if from < c && to >= c {
                c - 1
            } else if from > c && to <= c {
                c + 1
            } else {
                c
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeItem, FakeOpener, FakeOutputs, OutputHandle, Step, item};

    struct Rig {
        engine: Engine<FakeItem>,
        opener: FakeOpener,
        outputs: FakeOutputs,
    }

    impl Rig {
        fn new() -> Rig {
            let opener = FakeOpener::new();
            let outputs = FakeOutputs::new();
            let engine = Engine::new(Box::new(opener.clone()), Box::new(outputs.clone()));
            Rig {
                engine,
                opener,
                outputs,
            }
        }
        fn replace(&mut self, ids: &[&str], start: usize) {
            self.engine.handle(Command::Replace {
                items: ids.iter().map(|i| item(i)).collect(),
                start,
            });
        }
        fn pump(&mut self, n: usize) {
            for _ in 0..n {
                self.engine.pump();
            }
        }
        fn out(&self) -> OutputHandle {
            self.outputs.current().expect("the device is open")
        }
        /// How many devices the engine has opened over its life.
        fn opens(&self) -> usize {
            self.outputs.open_count()
        }
        /// Whether a device is open right now.
        fn device_open(&self) -> bool {
            self.outputs.is_open()
        }
        fn opened(&self) -> Vec<(String, u64)> {
            self.opener.opened()
        }
        fn current(&self) -> Option<usize> {
            self.engine.state().current
        }
        fn status(&self) -> Status {
            self.engine.state().status
        }
    }

    fn o(id: &str, at: u64) -> (String, u64) {
        (id.to_string(), at)
    }

    #[test]
    fn replace_plays_from_start() {
        let mut r = Rig::new();
        r.replace(&["a", "b", "c"], 1);
        assert_eq!(r.current(), Some(1));
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.opened(), vec![o("b", 0)]);
        assert_eq!(r.engine.state().queue.len(), 3);
        // An out-of-range start plays the first.
        r.replace(&["a", "b"], 9);
        assert_eq!(r.current(), Some(0));
        assert_eq!(r.opened().last(), Some(&o("a", 0)));
        // An empty queue is a stop.
        r.replace(&[], 0);
        assert_eq!(r.status(), Status::Stopped);
        assert_eq!(r.current(), None);
        assert!(r.engine.state().queue.is_empty());
    }

    #[test]
    fn end_of_track_moves_on_after_the_output_drains() {
        let mut r = Rig::new();
        r.opener.script("b", vec![Step::Pcm(50), Step::End]);
        r.replace(&["a", "b", "c"], 1);
        r.pump(1); // 50 frames written
        r.pump(1); // End
        assert_eq!(r.out().written_frames(), 50);
        r.out().advance(20);
        r.pump(3);
        assert_eq!(
            r.opened(),
            vec![o("b", 0)],
            "still playing what was written"
        );
        assert_eq!(r.current(), Some(1));
        assert_eq!(r.engine.state().position_ms, 20);
        r.out().advance(30);
        r.pump(1);
        assert_eq!(r.opened(), vec![o("b", 0), o("c", 0)]);
        assert_eq!(r.current(), Some(2));
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.engine.state().position_ms, 0);
    }

    #[test]
    fn end_of_queue_stops_at_the_head_of_the_last_track() {
        let mut r = Rig::new();
        r.opener.script("b", vec![Step::Pcm(10), Step::End]);
        r.replace(&["a", "b"], 1);
        r.pump(2);
        r.out().advance(10);
        r.pump(1);
        assert_eq!(r.status(), Status::Stopped);
        assert_eq!(r.current(), Some(1));
        assert_eq!(r.engine.state().position_ms, 0);
        assert_eq!(r.engine.pump(), None);
        // Play starts the last track again.
        r.engine.handle(Command::Play);
        assert_eq!(r.opened().last(), Some(&o("b", 0)));
        assert_eq!(r.status(), Status::Playing);
    }

    #[test]
    fn a_stop_releases_the_device_and_play_reopens_it() {
        let mut r = Rig::new();
        r.opener.script("a", vec![Step::Pcm(500)]);
        r.replace(&["a"], 0);
        r.pump(1);
        assert!(r.device_open(), "playing holds the device");
        let opened = r.opens();

        r.engine.handle(Command::Stop);
        assert_eq!(r.status(), Status::Stopped);
        assert!(!r.device_open(), "a stop lets the device go");
        assert_eq!(r.opens(), opened, "a stop opens nothing");
        // A stopped player is idle: no pump is asked for, so nothing wakes the machine.
        assert_eq!(r.engine.pump(), None);

        // Play opens it again, from the head.
        r.engine.handle(Command::Play);
        assert!(r.device_open());
        assert_eq!(r.opens(), opened + 1);
        assert_eq!(r.opened(), vec![o("a", 0), o("a", 0)]);
        assert_eq!(r.status(), Status::Playing);
    }

    #[test]
    fn running_off_the_end_of_the_queue_releases_the_device() {
        let mut r = Rig::new();
        r.opener.script("b", vec![Step::Pcm(10), Step::End]);
        r.replace(&["a", "b"], 1);
        r.pump(2);
        r.out().advance(10);
        r.pump(1);
        assert_eq!(r.status(), Status::Stopped);
        assert!(!r.device_open(), "the last track's end releases the device");
    }

    #[test]
    fn a_reopened_device_counts_its_frames_from_zero() {
        let mut r = Rig::new();
        r.opener
            .script("a", vec![Step::Pcm(100), Step::Waiting(Wait::Buffering)]);
        r.opener
            .script("a", vec![Step::Pcm(100), Step::Waiting(Wait::Buffering)]);
        r.replace(&["a"], 0);
        r.pump(1);
        r.out().advance(60);
        // Stop and play again: the new device starts its own count, and the position is the
        // head of the track rather than a leftover of the old device's frames.
        r.engine.handle(Command::Stop);
        r.engine.handle(Command::Play);
        r.pump(1);
        assert_eq!(r.engine.state().position_ms, 0);
        r.out().advance(30);
        r.pump(1);
        assert_eq!(
            r.engine.state().position_ms,
            30,
            "the position counts from the reopened device"
        );
    }

    #[test]
    fn a_long_pause_releases_the_device_and_play_reopens_it() {
        let mut r = Rig::new();
        r.opener.script("a", vec![Step::Pcm(500)]);
        r.replace(&["a"], 0);
        r.pump(1);
        r.engine.set_pause_release(Duration::from_millis(20));
        r.engine.handle(Command::Pause);
        assert!(r.device_open(), "a short pause keeps the device");
        // The pause asks for one more pump; before it is old enough, that is all it gets.
        assert!(r.engine.pump().is_some());
        assert!(r.device_open(), "not yet");
        // Well past the 20 ms above, so the next pump is the one that releases it.
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(
            r.engine.pump(),
            None,
            "the device went, so nothing is left to wait for"
        );
        assert!(!r.device_open(), "a long pause lets the device go");
        assert_eq!(r.status(), Status::Paused);
        // Play reopens it from where the pause left off.
        r.engine.handle(Command::Play);
        assert!(r.device_open());
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.opened().last(), Some(&o("a", 0)));
    }

    #[test]
    fn a_stop_does_not_wait_for_the_pause_timer() {
        let mut r = Rig::new();
        r.opener.script("a", vec![Step::Pcm(500)]);
        r.replace(&["a"], 0);
        r.pump(1);
        r.engine.set_pause_release(Duration::from_secs(3600));
        r.engine.handle(Command::Stop);
        assert!(!r.device_open(), "a stop releases at once, however short");
        // And a stopped player is not waiting on the pause timer either.
        assert_eq!(r.engine.pump(), None);
    }

    #[test]
    fn moving_the_queue_while_stopped_does_not_open_a_device() {
        let mut r = Rig::new();
        r.opener.script("a", vec![Step::Pcm(500)]);
        r.replace(&["a", "b"], 0);
        r.pump(1);
        r.engine.handle(Command::Stop);
        assert!(!r.device_open());
        let opens = r.opens();
        // Next and previous while stopped only move the position.
        r.engine.handle(Command::Next);
        r.engine.handle(Command::Previous);
        assert_eq!(r.opens(), opens, "nothing is opened while stopped");
        assert!(!r.device_open());
        assert_eq!(r.status(), Status::Stopped);
    }

    #[test]
    fn previous_restarts_after_three_seconds() {
        let mut r = Rig::new();
        r.opener.script("b", vec![Step::Pcm(4000)]);
        r.opener.script("b", vec![Step::Pcm(4000)]);
        r.replace(&["a", "b"], 1);
        r.pump(1);
        r.out().advance(3001);
        r.engine.handle(Command::Previous);
        assert_eq!(r.opened(), vec![o("b", 0), o("b", 0)]);
        assert_eq!(r.current(), Some(1));
        r.pump(1);
        r.out().advance(2999);
        r.pump(1);
        assert_eq!(r.engine.state().position_ms, 2999);
        r.engine.handle(Command::Previous);
        assert_eq!(r.opened().last(), Some(&o("a", 0)));
        assert_eq!(r.current(), Some(0));
        // On the first track it goes to its head.
        r.out().advance(10);
        r.engine.handle(Command::Previous);
        assert_eq!(r.opened().last(), Some(&o("a", 0)));
        assert_eq!(r.current(), Some(0));
        assert_eq!(r.engine.state().position_ms, 0);
    }

    fn bad() -> Vec<Step> {
        vec![Step::Fail(TrackError::Unplayable("no".into()))]
    }

    #[test]
    fn unplayable_tracks_are_skipped_and_three_in_a_row_stop() {
        let mut r = Rig::new();
        for id in ["t0", "t1", "t3", "t4", "t5"] {
            r.opener.script(id, bad());
        }
        r.replace(&["t0", "t1", "t2", "t3", "t4", "t5", "t6"], 0);
        r.pump(2); // t0 fails, t1 fails
        assert_eq!(r.current(), Some(2));
        assert_eq!(
            r.engine.state().error,
            Some(PlayerError::Unplayable {
                title: "t1".into(),
                reason: "no".into()
            })
        );
        r.pump(1); // t2 Pcm: skips reset
        r.pump(1); // t2 End
        r.out().advance(100);
        r.pump(1); // t3 opens
        assert_eq!(r.current(), Some(3));
        r.pump(3); // t3, t4, t5 fail
        assert_eq!(r.status(), Status::Stopped);
        assert_eq!(r.engine.state().error, Some(PlayerError::TooManyFailures));
        assert_eq!(r.current(), Some(5));
        assert!(!r.opened().iter().any(|(id, _)| id == "t6"));
    }

    #[test]
    fn network_error_pauses_and_play_resumes_at_the_same_position() {
        let mut r = Rig::new();
        r.opener.script(
            "a",
            vec![
                Step::Pcm(100),
                Step::Waiting(Wait::Buffering),
                Step::Fail(TrackError::Network("down".into())),
            ],
        );
        r.replace(&["a", "b"], 0);
        r.pump(1);
        r.out().advance(40);
        r.pump(1);
        assert_eq!(r.status(), Status::Paused);
        assert_eq!(
            r.engine.state().error,
            Some(PlayerError::Network("down".into()))
        );
        assert_eq!(r.engine.state().position_ms, 40);
        assert!(
            r.engine.pump().is_some(),
            "a pause asks for one more pump, to release the device when it runs long"
        );
        r.engine.handle(Command::Play);
        assert_eq!(r.opened(), vec![o("a", 0), o("a", 40)]);
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.engine.state().error, None);
        assert_eq!(r.engine.state().position_ms, 40);
        // An unauthorized token pauses the same way.
        r.opener
            .script("a", vec![Step::Fail(TrackError::Unauthorized)]);
        r.engine.handle(Command::Seek(70));
        r.pump(1);
        assert_eq!(r.status(), Status::Paused);
        assert_eq!(r.engine.state().error, Some(PlayerError::Unauthorized));
        assert_eq!(r.engine.state().position_ms, 70);
    }

    #[test]
    fn removing_and_moving_keep_current_on_the_playing_track() {
        let mut r = Rig::new();
        let ids = |r: &Rig| -> Vec<String> {
            r.engine
                .state()
                .queue
                .iter()
                .map(|e| e.id.clone())
                .collect()
        };
        r.replace(&["a", "b", "c", "d", "e"], 2);
        // Remove before: the playing track is not reopened.
        r.engine.handle(Command::Remove(0));
        assert_eq!(r.current(), Some(1));
        assert_eq!(ids(&r), ["b", "c", "d", "e"]);
        assert_eq!(r.opened(), vec![o("c", 0)]);
        // Remove after: nothing changes.
        r.engine.handle(Command::Remove(3));
        assert_eq!(r.current(), Some(1));
        assert_eq!(r.opened().len(), 1);
        // Move the playing track: current follows.
        r.engine.handle(Command::Move { from: 1, to: 2 });
        assert_eq!(ids(&r), ["b", "d", "c"]);
        assert_eq!(r.current(), Some(2));
        // Move another across it, both ways.
        r.engine.handle(Command::Move { from: 0, to: 2 });
        assert_eq!(ids(&r), ["d", "c", "b"]);
        assert_eq!(r.current(), Some(1));
        r.engine.handle(Command::Move { from: 2, to: 0 });
        assert_eq!(ids(&r), ["b", "d", "c"]);
        assert_eq!(r.current(), Some(2));
        assert_eq!(r.opened().len(), 1, "moves never reopen the track");
        // Remove the current: the next one plays, in the same state.
        r.engine.handle(Command::Move { from: 2, to: 1 });
        assert_eq!(ids(&r), ["b", "c", "d"]);
        assert_eq!(r.current(), Some(1));
        r.engine.handle(Command::Pause);
        r.engine.handle(Command::Remove(1));
        assert_eq!(ids(&r), ["b", "d"]);
        assert_eq!(r.current(), Some(1));
        assert_eq!(r.opened().last(), Some(&o("d", 0)));
        assert_eq!(r.status(), Status::Paused);
        // Remove the current when it is the last: stopped, at the head of the new last.
        r.engine.handle(Command::Remove(1));
        assert_eq!(r.status(), Status::Stopped);
        assert_eq!(ids(&r), ["b"]);
        assert_eq!(r.current(), Some(0));
        // Replace swaps the queue and plays.
        r.replace(&["x", "y"], 0);
        assert_eq!(r.current(), Some(0));
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(ids(&r), ["x", "y"]);
        r.engine.handle(Command::Remove(0));
        r.engine.handle(Command::Remove(0));
        assert_eq!(r.current(), None);
        assert_eq!(r.status(), Status::Stopped);
    }

    #[test]
    fn seek_past_the_end_is_clamped() {
        let mut r = Rig::new();
        r.opener.set_duration("a", 5000);
        r.replace(&["a"], 0);
        r.pump(1);
        assert_eq!(r.engine.state().duration_ms, Some(5000));
        r.engine.handle(Command::Seek(9000));
        assert_eq!(r.opened().last(), Some(&o("a", 5000)));
        assert_eq!(r.engine.state().position_ms, 5000);
        // Without a known length, the seek goes as asked.
        r.replace(&["z"], 0);
        r.engine.handle(Command::Seek(9000));
        assert_eq!(r.opened().last(), Some(&o("z", 9000)));
        // While stopped, only the position moves.
        r.engine.handle(Command::Stop);
        let n = r.opened().len();
        r.engine.handle(Command::Seek(1234));
        assert_eq!(r.opened().len(), n);
        assert_eq!(r.engine.state().position_ms, 1234);
        assert_eq!(r.status(), Status::Stopped);
        r.engine.handle(Command::Play);
        assert_eq!(r.opened().last(), Some(&o("z", 1234)));
    }

    #[test]
    fn volume_scales_the_samples() {
        let mut r = Rig::new();
        r.opener.script(
            "a",
            vec![Step::Pcm(3), Step::Waiting(Wait::Buffering), Step::Pcm(3)],
        );
        r.replace(&["a"], 0);
        r.engine.handle(Command::SetVolume(0.5));
        r.pump(1);
        assert_eq!(r.out().written(), vec![0.5; 3]);
        r.engine.handle(Command::SetVolume(7.0));
        assert_eq!(r.engine.state().volume, 1.0);
        r.pump(1);
        assert_eq!(r.out().written()[3..], [1.0; 3]);
        r.engine.handle(Command::SetVolume(-1.0));
        assert_eq!(r.engine.state().volume, 0.0);
    }

    #[test]
    fn a_lost_device_is_reopened_once_then_pauses() {
        let mut r = Rig::new();
        r.opener.script("a", vec![Step::Pcm(500)]);
        r.replace(&["a"], 0);
        r.pump(1);
        r.out().advance(200);
        r.out().fail("unplugged");
        r.pump(1);
        assert_eq!(r.outputs.open_count(), 2);
        assert_eq!(r.opened(), vec![o("a", 0), o("a", 200)]);
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.engine.state().position_ms, 200);
        // The new device is lost at once as well.
        r.out().fail("unplugged again");
        r.pump(1);
        assert_eq!(r.outputs.open_count(), 2);
        assert_eq!(r.status(), Status::Paused);
        assert_eq!(
            r.engine.state().error,
            Some(PlayerError::Output("unplugged again".into()))
        );
        // A device that cannot be opened pauses too.
        let mut r = Rig::new();
        r.replace(&["a"], 0);
        r.pump(1);
        r.outputs.refuse_next(1);
        r.out().fail("gone");
        r.pump(1);
        assert_eq!(r.status(), Status::Paused);
        assert!(matches!(
            r.engine.state().error,
            Some(PlayerError::Output(_))
        ));
        r.engine.handle(Command::Play);
        assert_eq!(r.status(), Status::Playing);
    }

    #[test]
    fn a_device_that_will_not_open_pauses_the_first_play() {
        let mut r = Rig::new();
        r.outputs.refuse_next(1);
        r.replace(&["a"], 0);
        assert_eq!(r.status(), Status::Paused);
        assert_eq!(
            r.engine.state().error,
            Some(PlayerError::Output("no device".into()))
        );
        assert!(r.opened().is_empty());
        r.engine.handle(Command::Play);
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.engine.state().error, None);
        assert_eq!(r.opened(), vec![o("a", 0)]);
    }

    #[test]
    fn reset_stops_clears_and_forgets() {
        let mut r = Rig::new();
        r.replace(&["a", "b"], 0);
        r.pump(1);
        r.engine.handle(Command::Reset);
        let s = r.engine.state();
        assert!(s.queue.is_empty());
        assert_eq!(s.current, None);
        assert_eq!(s.status, Status::Stopped);
        assert_eq!(s.position_ms, 0);
        assert_eq!(r.opener.events().last().map(String::as_str), Some("clear"));
        assert_eq!(r.engine.pump(), None);
    }

    #[test]
    fn preload_follows_the_current_track() {
        let mut r = Rig::new();
        r.replace(&["a", "b", "c"], 0);
        assert_eq!(r.opener.preloads(), [Some("b".to_string())]);
        r.engine.handle(Command::Next);
        assert_eq!(r.opener.preloads().last(), Some(&Some("c".to_string())));
        r.engine.handle(Command::Next);
        assert_eq!(r.opener.preloads().last(), Some(&None));
        r.engine.handle(Command::Append(vec![item("d")]));
        assert_eq!(r.opener.preloads().last(), Some(&Some("d".to_string())));
        r.engine.handle(Command::PlayNext(vec![item("e")]));
        assert_eq!(r.opener.preloads().last(), Some(&Some("e".to_string())));
        let n = r.opener.preloads().len();
        r.engine.handle(Command::SetVolume(0.3));
        r.pump(2);
        assert_eq!(r.opener.preloads().len(), n, "no repeats");
    }

    #[test]
    fn buffering_and_preparing_show_in_the_status() {
        let mut r = Rig::new();
        r.opener.script(
            "a",
            vec![
                Step::Waiting(Wait::Preparing),
                Step::Waiting(Wait::Buffering),
                Step::Pcm(10),
                Step::End,
            ],
        );
        r.replace(&["a"], 0);
        r.pump(1);
        assert_eq!(r.status(), Status::Preparing);
        r.pump(1);
        assert_eq!(r.status(), Status::Buffering);
        assert!(r.engine.pump().is_some());
        assert_eq!(r.status(), Status::Playing);
        r.engine.handle(Command::Pause);
        assert_eq!(r.status(), Status::Paused);
        assert!(r.engine.pump().is_some(), "the pause schedules the release");
        r.engine.handle(Command::Toggle);
        assert_eq!(r.status(), Status::Playing);
    }

    #[test]
    fn preload_is_asked_again_for_a_repeated_next_entry() {
        let mut r = Rig::new();
        r.replace(&["a", "b", "b"], 0);
        assert_eq!(r.opener.preloads(), [Some("b".to_string())]);
        r.engine.handle(Command::Next);
        assert_eq!(
            r.opener.preloads(),
            [Some("b".to_string()), Some("b".to_string())]
        );
    }

    #[test]
    fn reset_clears_a_stale_error() {
        let mut r = Rig::new();
        r.opener
            .script("a", vec![Step::Fail(TrackError::Unauthorized)]);
        r.replace(&["a"], 0);
        r.pump(1);
        assert_eq!(r.engine.state().error, Some(PlayerError::Unauthorized));
        r.engine.handle(Command::Reset);
        assert_eq!(r.engine.state().error, None);
    }

    #[test]
    fn one_pump_writes_every_small_chunk_the_device_has_room_for() {
        let mut r = Rig::new();
        r.opener.script(
            "a",
            vec![Step::Pcm(5), Step::Pcm(5), Step::Pcm(5), Step::Pcm(5)],
        );
        r.replace(&["a"], 0);
        r.pump(1);
        assert_eq!(r.out().written_frames(), 20);
    }

    #[test]
    fn jump_plays_the_chosen_track_from_its_head() {
        let mut r = Rig::new();
        r.replace(&["a", "b", "c"], 0);
        r.engine.handle(Command::Jump(2));
        assert_eq!(r.current(), Some(2));
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.opened().last(), Some(&o("c", 0)));
        let n = r.opened().len();
        r.engine.handle(Command::Jump(9));
        assert_eq!(r.opened().len(), n, "out of range is ignored");
        assert_eq!(r.current(), Some(2));
        // From a stop, it plays.
        r.engine.handle(Command::Stop);
        r.engine.handle(Command::Jump(1));
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.opened().last(), Some(&o("b", 0)));
    }

    #[test]
    fn appending_to_an_empty_queue_readies_the_first_track() {
        let mut r = Rig::new();
        r.engine.handle(Command::Append(vec![item("a"), item("b")]));
        assert_eq!(r.current(), Some(0));
        assert_eq!(r.status(), Status::Stopped);
        assert!(r.opened().is_empty());
        assert_eq!(r.opener.preloads(), [Some("b".to_string())]);
        r.engine.handle(Command::Play);
        assert_eq!(r.status(), Status::Playing);
        assert_eq!(r.opened(), vec![o("a", 0)]);
    }

    #[test]
    fn a_path_is_a_queue_item_titled_by_its_file_name() {
        let p = PathBuf::from("/music/a b.flac");
        assert_eq!(p.title(), "a b.flac");
        assert_eq!(QueueItem::duration_ms(&p), None);
    }
}

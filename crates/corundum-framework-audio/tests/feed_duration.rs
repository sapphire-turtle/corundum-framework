//! A feed's length is published the moment the decoder knows it, not only when the channel
//! is next drained (#126).

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use corundum_framework_audio::feed::spawn_feed;
use corundum_framework_audio::{FeedEvent, OutputConfig, TrackError, decode::Source};

const TARGET: OutputConfig = OutputConfig {
    sample_rate: 48_000,
    channels: 2,
};

/// The budget the length has to arrive in, once the decoder has it (#126 asks for a second).
const ARRIVAL: Duration = Duration::from_secs(1);

/// A 16-bit PCM WAV of a 440 Hz tone, with the 44-byte header written by hand.
fn wav_bytes(secs: f32, rate: u32, channels: u16) -> Vec<u8> {
    let frames = (secs * rate as f32) as u32;
    let data_len = frames * u32::from(channels) * 2;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    bytes.extend_from_slice(&(channels * 2).to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let t = i as f32 / rate as f32;
        let v = ((t * 440.0 * std::f32::consts::TAU).sin() * 0.5 * f32::from(i16::MAX)) as i16;
        for _ in 0..channels {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    bytes
}

/// A source over bytes already in memory. The decoder reads the file more than once, so
/// the position is its own and never sticks at the end. `byte_len` is `None` for a source
/// that says nothing about its own length.
///
struct MemSource {
    bytes: Arc<Vec<u8>>,
    pos: usize,
    byte_len: Option<u64>,
}

impl MemSource {
    fn new(bytes: Arc<Vec<u8>>, byte_len: Option<u64>) -> Self {
        Self {
            bytes,
            pos: 0,
            byte_len,
        }
    }
}

impl io::Read for MemSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.bytes.len() {
            return Ok(0);
        }
        let n = buf.len().min(self.bytes.len() - self.pos);
        buf[..n].copy_from_slice(&self.bytes[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl io::Seek for MemSource {
    fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
        let to = match pos {
            io::SeekFrom::Start(p) => p as i64,
            io::SeekFrom::End(p) => self.bytes.len() as i64 + p,
            io::SeekFrom::Current(p) => self.pos as i64 + p,
        };
        if to < 0 {
            return Err(io::Error::other("before the start"));
        }
        self.pos = to as usize;
        Ok(self.pos as u64)
    }
}

impl Source for MemSource {
    fn byte_len(&self) -> Option<u64> {
        self.byte_len
    }
}

/// A source that cannot be read at all.
struct BadSource;

impl io::Read for BadSource {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("the disk is gone"))
    }
}

impl io::Seek for BadSource {
    fn seek(&mut self, _pos: io::SeekFrom) -> io::Result<u64> {
        Err(io::Error::other("the disk is gone"))
    }
}

impl Source for BadSource {
    fn byte_len(&self) -> Option<u64> {
        None
    }
}

/// The length is there the moment the first block arrives, before anything else is polled.
///
/// The decoder stores the length on the shared counter before it sends its first block, so
/// once the first block is in hand the length must already be readable — or the engine's
/// `refresh` leaves the state without a length while the feed is still `Buffering` (#126).
#[test]
fn the_length_is_there_before_any_audio_is_polled() {
    let bytes = Arc::new(wav_bytes(0.5, 8_000, 1));
    let mut feed = spawn_feed(
        Box::new(MemSource::new(Arc::clone(&bytes), Some(bytes.len() as u64))),
        None,
        Some("wav".into()),
        0,
        TARGET,
    );
    // The length is read at the first block itself, not after the feed has run to its end.
    let start = Instant::now();
    let mut blocks = 0;
    let mut ms_at_first_block = None;
    while start.elapsed() < Duration::from_secs(5) {
        match feed.poll() {
            FeedEvent::Pcm(_) => {
                if blocks == 0 {
                    ms_at_first_block = feed.duration_ms();
                }
                blocks += 1;
                break;
            }
            FeedEvent::End => panic!("the feed ended before any audio"),
            FeedEvent::Failed(e) => panic!("the feed failed: {e:?}"),
            FeedEvent::Waiting(_) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    assert!(blocks > 0, "no audio was decoded within 5 s");
    let ms = ms_at_first_block.expect("no length once the first block had arrived");
    assert!((450..=550).contains(&ms), "length {ms} ms");
}

/// With a source that says nothing about its own length, `duration_ms` still arrives within
/// a second, and no audio is decoded before it does.
#[test]
fn the_length_arrives_from_a_source_that_reports_no_length() {
    let bytes = Arc::new(wav_bytes(0.5, 8_000, 1));
    let mut feed = spawn_feed(
        Box::new(MemSource::new(bytes, None)),
        None,
        Some("wav".into()),
        0,
        TARGET,
    );
    let start = Instant::now();
    let mut ms = None;
    let mut audio_before = false;
    while start.elapsed() < ARRIVAL {
        if let Some(found) = feed.duration_ms() {
            ms = Some(found);
            break;
        }
        // Nothing may be decoded before the length shows up. The length is re-read inside
        // the Pcm arm: that read happens after the block was received, hence after the
        // decoder stored it, so a correctly sequenced feed cannot fail here.
        if matches!(feed.poll(), FeedEvent::Pcm(_)) {
            audio_before = feed.duration_ms().is_none();
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        !audio_before,
        "audio arrived before the length did — the store is not sequenced ahead of the send"
    );
    let ms = match ms {
        Some(ms) => ms,
        None => panic!("no length arrived within {ARRIVAL:?}"),
    };
    assert!((450..=550).contains(&ms), "length {ms} ms");
}

/// A feed whose source fails reports `Unplayable`, and no length.
#[test]
fn a_feed_that_cannot_decode_reports_the_failure() {
    let mut feed = spawn_feed(Box::new(BadSource), None, Some("wav".into()), 0, TARGET);
    let start = Instant::now();
    let mut failed = None;
    while start.elapsed() < Duration::from_secs(5) {
        match feed.poll() {
            FeedEvent::Failed(e) => {
                failed = Some(e);
                break;
            }
            FeedEvent::Waiting(_) => std::thread::sleep(Duration::from_millis(1)),
            other => panic!("expected a failure, got {other:?}"),
        }
    }
    let failed = failed.expect("the feed never failed");
    assert!(
        matches!(failed, TrackError::Unplayable(_)),
        "a source that cannot be read is {failed:?}, not Unplayable"
    );
    assert_eq!(feed.duration_ms(), None);
}

/// The decoder thread is gone once its feed is dropped, one feed at a time.
#[test]
fn the_decoder_thread_ends_with_its_feed() {
    for _ in 0..20 {
        let before = corundum_framework_audio::feed::live_feeds();
        let bytes = Arc::new(wav_bytes(0.5, 8_000, 1));
        let mut feed = spawn_feed(
            Box::new(MemSource::new(Arc::clone(&bytes), Some(bytes.len() as u64))),
            None,
            Some("wav".into()),
            0,
            TARGET,
        );
        // Take one block so the thread is well into its work, then drop the feed.
        let _ = feed.poll();
        drop(feed);
        let start = Instant::now();
        while corundum_framework_audio::feed::live_feeds() > before {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "a decoder outlived its feed"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

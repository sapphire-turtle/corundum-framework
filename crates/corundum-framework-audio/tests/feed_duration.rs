//! A feed's length is published the moment the decoder knows it, not only when the channel
//! is next drained (#126).

use std::io;
use std::sync::Arc;
use std::time::Duration;

use corundum_framework_audio::feed::spawn_feed;
use corundum_framework_audio::{FeedEvent, OutputConfig, decode::Source};

const TARGET: OutputConfig = OutputConfig {
    sample_rate: 48_000,
    channels: 2,
};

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
/// the position is its own and never sticks at the end.
struct MemSource {
    bytes: Arc<Vec<u8>>,
    pos: usize,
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

impl Source for MemSource {
    fn byte_len(&self) -> Option<u64> {
        Some(self.bytes.len() as u64)
    }
}

/// The feed's length is there before any of its audio is polled.
///
/// The decoder stores the length and sends its first block before the player has drained
/// the channel, so `duration_ms` must not report `None` once the first block has arrived —
/// or the engine's `refresh` leaves the state without a length while the feed is still
/// `Buffering` (#126).
#[test]
fn the_length_is_there_before_any_audio_is_polled() {
    let bytes = Arc::new(wav_bytes(0.5, 8_000, 1));
    let mut feed = spawn_feed(
        Box::new(MemSource { bytes, pos: 0 }),
        None,
        Some("wav".into()),
        0,
        TARGET,
    );
    // Wait for the first block, the earliest moment the length can be known.
    let start = std::time::Instant::now();
    let mut saw_pcm = false;
    let mut ended = false;
    while !ended && start.elapsed() < Duration::from_secs(5) {
        match feed.poll() {
            FeedEvent::Pcm(p) => saw_pcm = !p.is_empty(),
            FeedEvent::End => ended = true,
            FeedEvent::Failed(e) => panic!("the feed failed: {e:?}"),
            FeedEvent::Waiting(_) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    assert!(saw_pcm, "no audio was decoded");
    assert!(ended, "the feed never ended");
    let ms = feed
        .duration_ms()
        .expect("no length once the audio has arrived");
    assert!((450..=550).contains(&ms), "length {ms} ms");
}

/// A source that says nothing about its length, and a decoder that needs the first block
/// to find out.
struct UnknownLenSource {
    bytes: Arc<Vec<u8>>,
    pos: usize,
}

impl io::Read for UnknownLenSource {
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

impl io::Seek for UnknownLenSource {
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

impl Source for UnknownLenSource {
    fn byte_len(&self) -> Option<u64> {
        None
    }
}

/// With no length to read off the header, `duration_ms` still arrives once the decoder
/// has decoded, within its wait.
#[test]
fn the_length_arrives_once_the_decoder_has_decoded() {
    let bytes = Arc::new(wav_bytes(0.5, 8_000, 1));
    let feed = spawn_feed(
        Box::new(UnknownLenSource { bytes, pos: 0 }),
        None,
        Some("wav".into()),
        0,
        TARGET,
    );
    let start = std::time::Instant::now();
    let mut ms = None;
    while start.elapsed() < Duration::from_secs(5) {
        ms = feed.duration_ms();
        if ms.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let ms = ms.unwrap_or_else(|| panic!("no length arrived within 5 s"));
    assert!((450..=550).contains(&ms), "length {ms} ms");
}

/// A feed whose source fails reports its failure, and no length.
#[test]
fn a_feed_that_cannot_decode_reports_the_failure() {
    let mut feed = spawn_feed(Box::new(BadSource), None, Some("wav".into()), 0, TARGET);
    let start = std::time::Instant::now();
    let mut failed = None;
    while start.elapsed() < Duration::from_secs(5) {
        match feed.poll() {
            FeedEvent::Failed(e) => {
                failed = Some(e);
                break;
            }
            FeedEvent::Waiting(_) => std::thread::sleep(Duration::from_millis(1)),
            other => panic!(
                "expected a failure, got {}",
                match other {
                    FeedEvent::Pcm(_) => "Pcm",
                    FeedEvent::End => "End",
                    FeedEvent::Failed(_) => "Failed",
                    FeedEvent::Waiting(_) => "Waiting",
                }
            ),
        }
    }
    assert!(failed.is_some(), "the feed never failed");
    assert_eq!(feed.duration_ms(), None);
}

/// The decoder thread is gone once its feed is dropped, even mid-track.
#[test]
fn the_decoder_thread_ends_with_its_feed() {
    let before = corundum_framework_audio::feed::live_feeds();
    for _ in 0..20 {
        let bytes = Arc::new(wav_bytes(0.5, 8_000, 1));
        let mut feed = spawn_feed(
            Box::new(MemSource { bytes, pos: 0 }),
            None,
            Some("wav".into()),
            0,
            TARGET,
        );
        // Take one block so the thread is well into its work, then drop the feed.
        let _ = feed.poll();
        drop(feed);
    }
    let start = std::time::Instant::now();
    while corundum_framework_audio::feed::live_feeds() > before {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "a decoder outlived its feed"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

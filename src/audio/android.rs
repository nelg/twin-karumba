//! Sound output for Android: AAudio (Android 8+) through the `ndk` crate, with
//! blocking writes, the same way the Linux build writes to PulseAudio. The mixer
//! thread hands over 44.1 kHz stereo 16-bit chunks.
//!
//! Phones differ, so there are a few ways to open the stream (`CONFIGS`): if one
//! fails, or the phone stops taking sound from it, the next one is tried. If the
//! stream breaks (headphones plugged in or out) it is opened again. What happens
//! is kept in `STATUS`, which the title screen shows on Android.

use super::RATE;
use ndk::audio::{AudioDirection, AudioFormat, AudioPerformanceMode, AudioStream, AudioStreamBuilder};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// One line about the sound output, for the title screen.
pub static STATUS: Mutex<String> = Mutex::new(String::new());

fn set_status(s: String) {
    if let Ok(mut st) = STATUS.lock() {
        *st = s;
    }
}

/// Ways to open the stream, tried in turn: (performance mode, sample rate we ask
/// for; 0 = the phone's own rate, and we convert from 44.1 kHz ourselves).
const CONFIGS: [(AudioPerformanceMode, i32); 4] = [
    (AudioPerformanceMode::LowLatency, RATE as i32),
    (AudioPerformanceMode::None, RATE as i32),
    (AudioPerformanceMode::LowLatency, 0),
    (AudioPerformanceMode::None, 0),
];

pub struct Output {
    stream: Option<AudioStream>,
    config: usize,
    /// the stream's sample rate (we convert to it if it isn't 44.1 kHz)
    rate: i32,
    resample_pos: f64,
    last: [i16; 2],
    buf: Vec<i16>,
    /// frames the phone has played, and when that last moved
    played: i64,
    played_at: Instant,
    status_at: Instant,
    chunks: u64,
    fails: u32,
}

// Rust note: the ndk crate doesn't mark AAudio streams as `Send`, to be careful.
// AAudio is fine with a stream used from another thread as long as only one thread
// uses it at a time, and after the move only the mixer thread ever touches it.
unsafe impl Send for Output {}

fn open_stream(config: usize) -> Result<AudioStream, String> {
    let (perf, rate) = CONFIGS[config];
    let mut b = AudioStreamBuilder::new()
        .map_err(|e| format!("BUILDER {e:?}"))?
        .direction(AudioDirection::Output)
        .channel_count(2)
        .format(AudioFormat::PCM_I16)
        .performance_mode(perf);
    if rate > 0 {
        b = b.sample_rate(rate);
    }
    let stream = b.open_stream().map_err(|e| format!("OPEN {e:?}"))?;
    let _ = stream.set_buffer_size_in_frames((super::CHUNK as i32 * 2).min(stream.buffer_capacity_in_frames()));
    stream.request_start().map_err(|e| format!("START {e:?}"))?;
    Ok(stream)
}

impl Output {
    pub fn open() -> Option<Output> {
        let mut out = Output {
            stream: None,
            config: 0,
            rate: RATE as i32,
            resample_pos: 0.0,
            last: [0, 0],
            buf: Vec::new(),
            played: 0,
            played_at: Instant::now(),
            status_at: Instant::now(),
            chunks: 0,
            fails: 0,
        };
        if out.try_open() { Some(out) } else { None }
    }

    /// Opens the stream with the current config, moving on to the next on failure.
    fn try_open(&mut self) -> bool {
        let mut errors = Vec::new();
        for _ in 0..CONFIGS.len() {
            match open_stream(self.config) {
                Ok(s) => {
                    self.rate = s.sample_rate();
                    self.played = s.frames_read();
                    self.played_at = Instant::now();
                    self.stream = Some(s);
                    return true;
                }
                Err(e) => {
                    errors.push(format!("{}:{e}", self.config));
                    self.config = (self.config + 1) % CONFIGS.len();
                }
            }
        }
        set_status(format!("NO SOUND {}", errors.join(" ")));
        false
    }

    pub fn name(&self) -> &'static str {
        "aaudio"
    }

    /// Converts our 44.1 kHz chunk to the stream's rate (linear), into `self.buf`.
    fn convert(&mut self, pcm: &[i16]) {
        self.buf.clear();
        if self.rate == RATE as i32 || self.rate <= 0 {
            self.buf.extend_from_slice(pcm);
            return;
        }
        let step = RATE as f64 / self.rate as f64;
        let frames = pcm.len() / 2;
        let get = |i: isize, c: usize, last: [i16; 2]| if i < 0 { last[c] as f64 } else { pcm[i as usize * 2 + c] as f64 };
        while self.resample_pos < frames as f64 {
            let i = self.resample_pos.floor() as isize;
            let t = self.resample_pos - i as f64;
            for c in 0..2 {
                let a = get(i - 1, c, self.last);
                let b = get(i, c, self.last);
                self.buf.push((a + (b - a) * t) as i16);
            }
            self.resample_pos += step;
        }
        self.resample_pos -= frames as f64;
        if frames > 0 {
            self.last = [pcm[frames * 2 - 2], pcm[frames * 2 - 1]];
        }
    }

    /// Drops the stream and moves on to the next way of opening it.
    fn next_config(&mut self, why: &str) {
        self.stream = None;
        self.fails += 1;
        self.config = (self.config + 1) % CONFIGS.len();
        set_status(format!("SOUND {why}, TRYING WAY {}", self.config + 1));
    }

    /// Blocks until AAudio took the chunk. Never gives up: a broken or stuck stream
    /// is reopened (the chunk is dropped while there's no stream).
    pub fn write(&mut self, pcm: &[i16]) -> bool {
        self.chunks += 1;
        if self.stream.is_none() {
            std::thread::sleep(Duration::from_millis(200));
            if !self.try_open() {
                return true;
            }
        }
        self.convert(pcm);
        let stream = self.stream.as_ref().unwrap();
        let frames = self.buf.len() / 2;
        let mut done = 0usize;
        while done < frames {
            let left = &self.buf[done * 2..];
            // Rust note: `write` is unsafe because AAudio reads raw memory; `left`
            // holds (frames - done) stereo frames of i16, as promised.
            match unsafe { stream.write(left.as_ptr().cast(), (frames - done) as i32, 300_000_000) } {
                Ok(0) => break, // the phone isn't taking sound: checked below
                Ok(n) => done += n as usize,
                Err(e) => {
                    // ndk 0.9 bug: `write` only treats 0 as success, so a normal
                    // "wrote n frames" (n > 0) arrives here as an error code n.
                    let n = i32::from(e);
                    if n > 0 {
                        done += n as usize;
                    } else {
                        let why = format!("LOST {e:?}");
                        self.next_config(&why);
                        return true;
                    }
                }
            }
        }
        // is the phone actually playing what we write?
        let read = stream.frames_read();
        if read != self.played {
            self.played = read;
            self.played_at = Instant::now();
        } else if self.played_at.elapsed() > Duration::from_secs(2) {
            let why = format!("STUCK {:?}", stream.state());
            self.next_config(&why);
            return true;
        }
        if self.status_at.elapsed() > Duration::from_millis(500) {
            self.status_at = Instant::now();
            let (perf, _) = CONFIGS[self.config];
            set_status(format!(
                "AAUDIO WAY {} {:?} {} HZ {:?} PLAYED {} XRUN {} MIX {} RETRY {}",
                self.config + 1,
                perf,
                self.rate,
                stream.state(),
                read,
                stream.x_run_count(),
                self.chunks,
                self.fails
            ));
        }
        true
    }
}

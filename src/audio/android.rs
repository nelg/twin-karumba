//! Sound output for Android: AAudio (Android 8+) through the `ndk` crate, with
//! blocking writes, the same way the Linux build writes to PulseAudio. The mixer
//! thread hands over 44.1 kHz stereo 16-bit chunks; AAudio converts the rate.
//! If the stream breaks (headphones plugged in or out, another app takes the
//! output), it is opened again.

use super::RATE;
use ndk::audio::{AudioDirection, AudioFormat, AudioPerformanceMode, AudioStream, AudioStreamBuilder};
use std::sync::Mutex;

/// What happened with the sound output (shown small on the title screen on Android).
pub static STATUS: Mutex<String> = Mutex::new(String::new());

fn set_status(s: String) {
    if let Ok(mut st) = STATUS.lock() {
        *st = s;
    }
}

pub struct Output {
    stream: Option<AudioStream>,
    fails: u32,
}

// Rust note: the ndk crate doesn't mark AAudio streams as `Send`, to be careful.
// AAudio is fine with a stream used from another thread as long as only one thread
// uses it at a time, and after the move only the mixer thread ever touches it.
unsafe impl Send for Output {}

fn open_stream() -> Result<AudioStream, String> {
    let stream = AudioStreamBuilder::new()
        .map_err(|e| format!("builder: {e:?}"))?
        .direction(AudioDirection::Output)
        .channel_count(2)
        .format(AudioFormat::PCM_I16)
        .sample_rate(RATE as i32)
        .performance_mode(AudioPerformanceMode::LowLatency)
        .open_stream()
        .map_err(|e| format!("open: {e:?}"))?;
    // room for a couple of our chunks, so a blocking write never waits long
    let _ = stream.set_buffer_size_in_frames((super::CHUNK as i32 * 2).min(stream.buffer_capacity_in_frames()));
    stream.request_start().map_err(|e| format!("start: {e:?}"))?;
    set_status(format!("AAUDIO {} HZ", stream.sample_rate()));
    Ok(stream)
}

impl Output {
    pub fn open() -> Option<Output> {
        match open_stream() {
            Ok(stream) => Some(Output { stream: Some(stream), fails: 0 }),
            Err(e) => {
                set_status(format!("NO SOUND: {e}"));
                None
            }
        }
    }

    pub fn name(&self) -> &'static str {
        "aaudio"
    }

    /// Blocks until AAudio took the whole chunk. Never gives up: if the stream
    /// breaks it is reopened (or the chunk is dropped while it can't be).
    pub fn write(&mut self, pcm: &[i16]) -> bool {
        if self.stream.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(200));
            match open_stream() {
                Ok(s) => {
                    self.stream = Some(s);
                    self.fails = 0;
                }
                Err(e) => {
                    self.fails += 1;
                    set_status(format!("NO SOUND: {e} ({})", self.fails));
                    return true;
                }
            }
        }
        let stream = self.stream.as_ref().unwrap();
        let mut done = 0usize;
        let frames = pcm.len() / 2;
        while done < frames {
            let left = &pcm[done * 2..];
            // Rust note: `write` is unsafe because AAudio reads raw memory; `left`
            // holds (frames - done) stereo frames of i16, as promised.
            let r = unsafe { stream.write(left.as_ptr().cast(), (frames - done) as i32, 500_000_000) };
            match r {
                Ok(n) => done += n as usize,
                Err(e) => {
                    set_status(format!("SOUND LOST: {e:?}, REOPENING"));
                    self.stream = None;
                    return true;
                }
            }
        }
        true
    }
}

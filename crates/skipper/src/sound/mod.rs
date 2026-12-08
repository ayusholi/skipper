//! Synthesized robot beeps, played on their own thread so drawing never waits.
//!
//! The audio device is opened when there's something to play and let go again a few
//! seconds later: an open stream wakes the CPU all the time, even when silent.

mod cues;
mod synth;

use std::num::NonZero;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::Duration;

use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink};

pub use cues::{Cue, audible, sound_for};
pub use synth::Sound;

/// Sounds waiting their turn. Beyond this they're dropped: a late beep is noise.
const QUEUE: usize = 3;
/// Let the device go after this long with nothing to play.
const IDLE_CLOSE: Duration = Duration::from_secs(3);
/// Extra wait after a sound, covering the device's own buffering.
const TAIL: Duration = Duration::from_millis(60);

/// Handle to the sound thread.
pub struct Player {
    queue: Option<SyncSender<Sound>>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    /// `volume` is 0..=1.
    pub fn new(volume: f32) -> Player {
        let (queue, requests) = sync_channel(QUEUE);
        let spawned = std::thread::Builder::new()
            .name("skipper-sound".into())
            .spawn(move || run(requests, volume));
        match spawned {
            Ok(thread) => Player {
                queue: Some(queue),
                thread: Some(thread),
            },
            Err(e) => {
                log!("no sound, couldn't start its thread: {e}");
                Player {
                    queue: None,
                    thread: None,
                }
            }
        }
    }

    /// Queue a sound. Never blocks.
    pub fn play(&self, sound: Sound) {
        if let Some(queue) = &self.queue {
            let _ = queue.try_send(sound);
        }
    }

    /// Play out whatever is queued, then stop the thread.
    pub fn finish(mut self) {
        self.queue = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Device {
    sink: MixerDeviceSink,
    /// Set by the stream when the device fails or goes away.
    broken: Arc<AtomicBool>,
}

fn open() -> Result<Device, Box<dyn std::error::Error>> {
    let broken = Arc::new(AtomicBool::new(false));
    let flag = broken.clone();
    let mut sink = DeviceSinkBuilder::from_default_device()?
        .with_error_callback(move |_| flag.store(true, Ordering::Relaxed))
        .open_stream()?;
    sink.log_on_drop(false);
    Ok(Device { sink, broken })
}

fn run(requests: Receiver<Sound>, volume: f32) {
    let mut device: Option<Device> = None;
    let mut warned = false;
    loop {
        let sound = if device.is_some() {
            match requests.recv_timeout(IDLE_CLOSE) {
                Ok(s) => s,
                Err(RecvTimeoutError::Timeout) => {
                    device = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match requests.recv() {
                Ok(s) => s,
                Err(_) => return,
            }
        };
        let played = catch_unwind(AssertUnwindSafe(|| {
            play_on(&mut device, sound, volume, &mut warned)
        }));
        if played.is_err() {
            log!("playing {sound:?} panicked, carrying on");
            device = None;
        }
    }
}

/// Play one sound to the end. A missing device is logged the first time only, and
/// tried again for the next sound in case one has been plugged in.
fn play_on(device: &mut Option<Device>, sound: Sound, volume: f32, warned: &mut bool) {
    if device
        .as_ref()
        .is_some_and(|d| d.broken.load(Ordering::Relaxed))
    {
        *device = None;
    }
    if device.is_none() {
        match open() {
            Ok(d) => *device = Some(d),
            Err(e) => {
                if !*warned {
                    log!("no audio device, carrying on silently: {e}");
                    *warned = true;
                }
                return;
            }
        }
    }
    let Some(d) = device else { return };
    let samples = synth::render(sound, volume);
    let length = Duration::from_secs_f32(samples.len() as f32 / synth::SAMPLE_RATE as f32);
    const MONO: NonZero<u16> = NonZero::new(1).unwrap();
    const RATE: NonZero<u32> = NonZero::new(synth::SAMPLE_RATE).unwrap();
    d.sink.mixer().add(SamplesBuffer::new(MONO, RATE, samples));
    std::thread::sleep(length + TAIL);
}

/// `--demo-sounds`: play each one in turn, by name.
pub fn demo(volume: f32) {
    let player = Player::new(volume);
    for sound in Sound::ALL {
        log!("demo sound: {sound:?}");
        player.play(sound);
        std::thread::sleep(Duration::from_millis(1500));
    }
    player.finish();
}

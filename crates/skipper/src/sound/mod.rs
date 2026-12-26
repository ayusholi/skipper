//! Synthesized robot beeps and the spoken voice, played on their own thread so drawing never waits.
//!
//! The audio device is opened when there's something to play and let go again a few
//! seconds later: an open stream wakes the CPU all the time, even when silent.

mod cues;
mod synth;
mod voice;

use std::num::NonZero;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, sync_channel};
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

/// Something for the sound thread to play.
enum Clip {
    Beep(Sound),
    /// Spoken line `id`: samples at `voice::RATE`, at full volume.
    Speech(u64, Vec<f32>),
}

/// Told when spoken line `id` starts playing, and for how long; None if it won't.
pub type Started = Box<dyn Fn(u64, Option<Duration>) + Send + Sync>;

/// Shared by the player and its threads.
struct Lines {
    /// The one spoken line still worth saying (0: none). Older ones are dropped.
    wanted: AtomicU64,
    started: Started,
}

impl Lines {
    fn wanted(&self, id: u64) -> bool {
        self.wanted.load(Ordering::Relaxed) == id
    }
}

/// Handle to the sound thread (and the voice thread, which feeds it).
pub struct Player {
    queue: Option<SyncSender<Clip>>,
    voice: Option<Sender<(u64, String)>>,
    lines: Arc<Lines>,
    next_id: AtomicU64,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    /// `volume` is 0..=1. `voice` starts the voice thread.
    pub fn new(volume: f32, voice: bool, started: Started) -> Player {
        let lines = Arc::new(Lines {
            wanted: AtomicU64::new(0),
            started,
        });
        let (queue, requests) = sync_channel(QUEUE);
        let for_thread = lines.clone();
        let spawned = std::thread::Builder::new()
            .name("skipper-sound".into())
            .spawn(move || run(requests, volume, &for_thread));
        let (queue, voice, thread) = match spawned {
            Ok(thread) => {
                let voice = voice
                    .then(|| voice::spawn(queue.clone(), lines.clone()))
                    .flatten();
                (Some(queue), voice, Some(thread))
            }
            Err(e) => {
                log!("no sound, couldn't start its thread: {e}");
                (None, None, None)
            }
        };
        Player {
            queue,
            voice,
            lines,
            next_id: AtomicU64::new(1),
            thread,
        }
    }

    /// Queue a sound. Never blocks.
    pub fn play(&self, sound: Sound) {
        if let Some(queue) = &self.queue {
            let _ = queue.try_send(Clip::Beep(sound));
        }
    }

    /// Say `line` aloud, a second or two from now, dropping any line not yet
    /// started. Its id, which `started` will be told; None if the voice is off.
    pub fn speak(&self, line: &str) -> Option<u64> {
        let voice = self.voice.as_ref()?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.lines.wanted.store(id, Ordering::Relaxed);
        voice.send((id, line.to_owned())).ok()?;
        Some(id)
    }

    /// Drop the spoken line that hasn't started yet, if any.
    pub fn hush(&self) {
        self.lines.wanted.store(0, Ordering::Relaxed);
    }

    /// Play out whatever is queued, then stop the thread.
    pub fn finish(mut self) {
        self.queue = None;
        self.voice = None;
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

fn run(requests: Receiver<Clip>, volume: f32, lines: &Lines) {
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
        let what = match &sound {
            Clip::Beep(s) => format!("{s:?}"),
            Clip::Speech(id, _) if !lines.wanted(*id) => continue,
            Clip::Speech(..) => "a spoken line".into(),
        };
        let played = catch_unwind(AssertUnwindSafe(|| {
            play_on(&mut device, sound, volume, &mut warned, lines)
        }));
        if played.is_err() {
            log!("playing {what} panicked, carrying on");
            device = None;
        }
    }
}

/// Play one sound to the end. A missing device is logged the first time only, and
/// tried again for the next sound in case one has been plugged in.
fn play_on(device: &mut Option<Device>, clip: Clip, volume: f32, warned: &mut bool, lines: &Lines) {
    let speech = match clip {
        Clip::Speech(id, _) => Some(id),
        Clip::Beep(_) => None,
    };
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
                if let Some(id) = speech {
                    (lines.started)(id, None);
                }
                return;
            }
        }
    }
    let Some(d) = device else { return };
    const MONO: NonZero<u16> = NonZero::new(1).unwrap();
    const BEEP_RATE: NonZero<u32> = NonZero::new(synth::SAMPLE_RATE).unwrap();
    const VOICE_RATE: NonZero<u32> = NonZero::new(voice::RATE).unwrap();
    let (samples, rate) = match clip {
        Clip::Beep(sound) => (synth::render(sound, volume), BEEP_RATE),
        Clip::Speech(_, s) => (s.into_iter().map(|x| x * volume).collect(), VOICE_RATE),
    };
    let length = Duration::from_secs_f32(samples.len() as f32 / rate.get() as f32);
    if let Some(id) = speech {
        (lines.started)(id, Some(length));
    }
    d.sink.mixer().add(SamplesBuffer::new(MONO, rate, samples));
    std::thread::sleep(length + TAIL);
}

/// `--demo-sounds`: play each one in turn, by name.
pub fn demo(volume: f32) {
    let player = Player::new(volume, false, Box::new(|_, _| {}));
    for sound in Sound::ALL {
        log!("demo sound: {sound:?}");
        player.play(sound);
        std::thread::sleep(Duration::from_millis(1500));
    }
    player.finish();
}

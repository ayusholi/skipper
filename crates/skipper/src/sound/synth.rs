//! Every sound is built here from oscillators, pitch sweeps and envelopes. No samples.
//! Pure: a sound in, samples out.

use std::f32::consts::{PI, TAU};

pub const SAMPLE_RATE: u32 = 48_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// Two quick upward blips.
    Chirp,
    /// A beep sliding up.
    Rise,
    /// A beep sliding down.
    Fall,
    /// A soft motor spinning up and settling.
    Whirr,
    /// Questioning two-tone: level, then lifting.
    Hmm,
    /// Happy run of short notes climbing.
    Trill,
    /// A long, wobbly slide down.
    Sleepy,
    /// Air rushing past: filtered noise that swells and fades.
    Whoosh,
    /// The broken voice box: bursts of band-passed noise with two dropouts.
    Static,
    /// A pitch-bent blip, for jumps.
    Boing,
    /// A soft, low knock, like something heavy landing.
    Thud,
    /// "Bliip-ip-ip": one longer blip and two quick ones, while he gets his words ready.
    Blip,
    /// One stroke of a broom.
    Sweep,
    /// Two hands meeting.
    Clap,
    /// Four notes on the keys.
    Tune,
    /// A cloth on glass.
    Squeak,
}

impl Sound {
    /// The sound called `name` in snake_case (as written in activity scripts).
    #[allow(dead_code)]
    pub fn from_name(name: &str) -> Option<Sound> {
        Some(match name {
            "chirp" => Sound::Chirp,
            "rise" => Sound::Rise,
            "fall" => Sound::Fall,
            "whirr" => Sound::Whirr,
            "hmm" => Sound::Hmm,
            "trill" => Sound::Trill,
            "sleepy" => Sound::Sleepy,
            "whoosh" => Sound::Whoosh,
            "static" => Sound::Static,
            "boing" => Sound::Boing,
            "thud" => Sound::Thud,
            "blip" => Sound::Blip,
            "sweep" => Sound::Sweep,
            "clap" => Sound::Clap,
            "tune" => Sound::Tune,
            "squeak" => Sound::Squeak,
            _ => return None,
        })
    }

    pub const ALL: [Sound; 16] = [
        Sound::Chirp,
        Sound::Rise,
        Sound::Fall,
        Sound::Whirr,
        Sound::Hmm,
        Sound::Trill,
        Sound::Sleepy,
        Sound::Whoosh,
        Sound::Static,
        Sound::Boing,
        Sound::Thud,
        Sound::Blip,
        Sound::Sweep,
        Sound::Clap,
        Sound::Tune,
        Sound::Squeak,
    ];
}

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Triangle,
    /// A square with its corners rounded off, so it doesn't rasp.
    Square,
}

/// One note. Times in seconds, pitches in Hz.
#[derive(Clone, Copy)]
struct Note {
    at: f32,
    len: f32,
    from: f32,
    to: f32,
    wave: Wave,
    gain: f32,
    /// (rate Hz, depth as a fraction of the pitch).
    vibrato: (f32, f32),
    /// (rate Hz, depth 0..=1) of a loudness flutter.
    flutter: (f32, f32),
}

const NOTE: Note = Note {
    at: 0.0,
    len: 0.1,
    from: 880.0,
    to: 880.0,
    wave: Wave::Sine,
    gain: 0.8,
    vibrato: (0.0, 0.0),
    flutter: (0.0, 0.0),
};

const ATTACK: f32 = 0.008;

fn notes(sound: Sound) -> Vec<Note> {
    let note = |at, len, from, to, wave, gain| Note {
        at,
        len,
        from,
        to,
        wave,
        gain,
        ..NOTE
    };
    use Wave::{Sine, Square, Triangle};
    match sound {
        Sound::Chirp => vec![
            note(0.0, 0.07, 900.0, 1500.0, Sine, 0.8),
            note(0.09, 0.08, 1200.0, 2000.0, Sine, 0.7),
        ],
        Sound::Rise => vec![Note {
            vibrato: (18.0, 0.015),
            ..note(0.0, 0.22, 520.0, 1250.0, Triangle, 0.9)
        }],
        Sound::Fall => vec![Note {
            vibrato: (14.0, 0.015),
            ..note(0.0, 0.26, 1100.0, 430.0, Triangle, 0.9)
        }],
        Sound::Whirr => {
            let motor = Note {
                flutter: (34.0, 0.6),
                ..NOTE
            };
            vec![
                Note {
                    len: 0.3,
                    from: 190.0,
                    to: 430.0,
                    wave: Triangle,
                    gain: 0.7,
                    ..motor
                },
                Note {
                    at: 0.3,
                    len: 0.2,
                    from: 430.0,
                    to: 330.0,
                    wave: Triangle,
                    gain: 0.5,
                    ..motor
                },
                // A faint upper partial, so small speakers can carry it.
                Note {
                    len: 0.5,
                    from: 760.0,
                    to: 1300.0,
                    gain: 0.15,
                    ..motor
                },
            ]
        }
        Sound::Hmm => vec![
            Note {
                vibrato: (7.0, 0.01),
                ..note(0.0, 0.13, 560.0, 540.0, Square, 0.45)
            },
            Note {
                vibrato: (9.0, 0.02),
                ..note(0.18, 0.24, 640.0, 920.0, Square, 0.45)
            },
        ],
        Sound::Trill => [988.0, 1319.0, 1175.0, 1568.0, 1397.0, 1976.0]
            .into_iter()
            .enumerate()
            .map(|(i, f)| note(i as f32 * 0.062, 0.058, f, f * 1.04, Sine, 0.75))
            .collect(),
        Sound::Sleepy => vec![Note {
            vibrato: (5.5, 0.035),
            ..note(0.0, 0.58, 700.0, 260.0, Sine, 0.8)
        }],
        // Not made of notes: see `render`.
        Sound::Whoosh | Sound::Static | Sound::Sweep | Sound::Clap => Vec::new(),
        Sound::Tune => [523.0, 659.0, 784.0, 659.0]
            .into_iter()
            .enumerate()
            .map(|(i, f)| note(i as f32 * 0.13, 0.15, f, f, Triangle, 0.6))
            .collect(),
        Sound::Squeak => vec![
            note(0.0, 0.12, 1250.0, 1700.0, Sine, 0.45),
            note(0.15, 0.13, 1650.0, 1300.0, Sine, 0.4),
        ],
        Sound::Blip => vec![
            note(0.0, 0.13, 1100.0, 1250.0, Sine, 0.7),
            note(0.17, 0.045, 1500.0, 1520.0, Sine, 0.6),
            note(0.24, 0.045, 1700.0, 1720.0, Sine, 0.55),
        ],
        // A low tone dropping a little, gone almost at once.
        Sound::Thud => vec![note(0.0, 0.15, 110.0, 70.0, Sine, 0.95)],
        // Springs out low, bends up, then sags.
        Sound::Boing => vec![
            Note {
                vibrato: (22.0, 0.05),
                ..note(0.0, 0.1, 260.0, 780.0, Sine, 0.85)
            },
            Note {
                vibrato: (22.0, 0.05),
                ..note(0.09, 0.16, 780.0, 330.0, Sine, 0.8)
            },
        ],
    }
}

/// Mono samples at [`SAMPLE_RATE`], within -1..=1, scaled by `volume` (0..=1).
pub fn render(sound: Sound, volume: f32) -> Vec<f32> {
    let noise = match sound {
        Sound::Whoosh => Some(whoosh()),
        Sound::Static => Some(crackle()),
        // Dry and even, and a slap that is gone at once.
        Sound::Sweep => Some(brushed(0.3, 1900.0, |t| (PI * t).sin())),
        Sound::Clap => Some(brushed(0.13, 1300.0, |t| {
            (t / 0.04).min(1.0) * (1.0 - t).powi(4)
        })),
        _ => None,
    };
    if let Some(noise) = noise {
        return noise.into_iter().map(|s| s * volume).collect();
    }
    let notes = notes(sound);
    let index = |seconds: f32| (seconds * SAMPLE_RATE as f32).round() as usize;
    let total = notes.iter().map(|n| index(n.at + n.len)).max().unwrap_or(0);
    let mut out = vec![0.0f32; total];
    for n in &notes {
        add(&mut out[index(n.at)..index(n.at + n.len)], n);
    }
    for s in &mut out {
        *s = s.clamp(-1.0, 1.0) * volume;
    }
    out
}

/// Noise through a low-pass whose pitch rises and falls, like something passing.
fn whoosh() -> Vec<f32> {
    const SECONDS: f32 = 0.55;
    const PEAK: f32 = 0.7;
    let rate = SAMPLE_RATE as f32;
    let len = (SECONDS * rate) as usize;
    // A fixed seed: the same whoosh every time.
    let mut rng = fastrand::Rng::with_seed(7);
    let (mut low, mut band) = (0.0f32, 0.0f32);
    let mut out: Vec<f32> = (0..len)
        .map(|i| {
            let t = i as f32 / (len - 1) as f32;
            let swell = (PI * t).sin();
            let cutoff = 350.0 + 1600.0 * swell;
            // State-variable filter.
            let f = 2.0 * (PI * cutoff / rate).sin();
            let noise = rng.f32() * 2.0 - 1.0;
            low += f * band;
            let high = noise - low - 0.6 * band;
            band += f * high;
            low * swell * swell
        })
        .collect();
    let loudest = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if loudest > 0.0 {
        out.iter_mut().for_each(|s| *s *= PEAK / loudest);
    }
    out
}

/// Noise round `pitch`, as loud over its length (0 to 1) as `shape` says.
fn brushed(seconds: f32, pitch: f32, shape: impl Fn(f32) -> f32) -> Vec<f32> {
    let rate = SAMPLE_RATE as f32;
    let len = (seconds * rate) as usize;
    let mut rng = fastrand::Rng::with_seed(5);
    let (mut low, mut band) = (0.0f32, 0.0f32);
    let f = 2.0 * (PI * pitch / rate).sin();
    let mut out: Vec<f32> = (0..len)
        .map(|i| {
            low += f * band;
            let high = rng.f32() * 2.0 - 1.0 - low - 0.5 * band;
            band += f * high;
            band * shape(i as f32 / (len - 1) as f32)
        })
        .collect();
    let loudest = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    out.iter_mut().for_each(|s| *s *= 0.55 / loudest.max(1e-6));
    out
}

/// Band-passed noise in short bursts, with two dropouts where the speaker cuts out.
fn crackle() -> Vec<f32> {
    const SECONDS: f32 = 0.35;
    const PEAK: f32 = 0.6;
    /// Silent stretches, in seconds, each a little over a burst long.
    const DROPOUTS: [(f32, f32); 2] = [(0.115, 0.15), (0.245, 0.275)];
    let rate = SAMPLE_RATE as f32;
    let len = (SECONDS * rate) as usize;
    let mut rng = fastrand::Rng::with_seed(11);
    let (mut low, mut band) = (0.0f32, 0.0f32);
    let f = 2.0 * (PI * 1400.0 / rate).sin();
    let mut gain = 0.0f32;
    let mut out: Vec<f32> = (0..len)
        .map(|i| {
            let t = i as f32 / rate;
            // A new random burst level every ~12 ms.
            if i % 576 == 0 {
                gain = 0.4 + 0.6 * rng.f32();
            }
            let noise = rng.f32() * 2.0 - 1.0;
            low += f * band;
            let high = noise - low - 0.25 * band;
            band += f * high;
            // Cut out and back in over a few ms, so the edges don't click.
            let open = DROPOUTS.iter().fold(1.0f32, |g, (a, b)| {
                g.min(((t - a).abs().min((t - b).abs()) / 0.004).min(1.0))
                    .min(if t >= *a && t < *b { 0.0 } else { 1.0 })
            });
            // Fade in and out so the ends don't click.
            let edge = (t / 0.01).min(((SECONDS - t) / 0.02).min(1.0)).min(1.0);
            band * gain * edge * open
        })
        .collect();
    let loudest = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if loudest > 0.0 {
        out.iter_mut().for_each(|s| *s *= PEAK / loudest);
    }
    out
}

fn add(out: &mut [f32], n: &Note) {
    let len = out.len();
    let rate = SAMPLE_RATE as f32;
    // Long enough to avoid a click, and never the whole note.
    let release = (n.len * 0.4).min(0.15);
    let mut phase = 0.0f32; // in cycles
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / rate;
        let left = (len - 1 - i) as f32 / rate;
        // Raised-cosine fades: silent at both ends of the note.
        let fade = |x: f32| 0.5 - 0.5 * (PI * x.min(1.0)).cos();
        let envelope = fade(t / ATTACK) * fade(left / release);
        let (flutter_hz, flutter_depth) = n.flutter;
        let flutter = 1.0 - flutter_depth * (0.5 - 0.5 * (TAU * flutter_hz * t).cos());
        let x = (TAU * phase).sin();
        let value = match n.wave {
            Wave::Sine => x,
            Wave::Triangle => x.asin() * 2.0 / PI,
            Wave::Square => (3.0 * x).tanh(),
        };
        *s += value * envelope * flutter * n.gain;

        // Sweep evenly by ear (exponentially), with the vibrato on top.
        let pitch = n.from * (n.to / n.from).powf(t / n.len);
        let (vib_hz, vib_depth) = n.vibrato;
        let pitch = pitch * (1.0 + vib_depth * (TAU * vib_hz * t).sin());
        phase = (phase + pitch / rate).fract();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::snake_case;

    #[test]
    fn sound_round_trips_through_its_snake_case_name() {
        for v in Sound::ALL {
            assert_eq!(Sound::from_name(&snake_case(&format!("{v:?}"))), Some(v));
        }
        assert_eq!(Sound::from_name("nonsense"), None);
    }

    #[test]
    fn every_sound_is_under_point_six_seconds() {
        for s in Sound::ALL {
            let secs = render(s, 1.0).len() as f32 / SAMPLE_RATE as f32;
            assert!(secs > 0.1 && secs < 0.6, "{s:?}: {secs}");
        }
    }

    #[test]
    fn static_and_boing_render_short_and_in_range() {
        for s in [Sound::Static, Sound::Boing] {
            let samples = render(s, 0.5);
            assert!(!samples.is_empty(), "{s:?}");
            let secs = samples.len() as f32 / SAMPLE_RATE as f32;
            assert!(secs < 0.5, "{s:?}: {secs}");
            let peak = samples.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.0 && peak <= 0.5, "{s:?}: {peak}");
        }
    }

    #[test]
    fn thud_renders_short_and_low() {
        let samples = render(Sound::Thud, 1.0);
        let secs = samples.len() as f32 / SAMPLE_RATE as f32;
        assert!(secs > 0.1 && secs < 0.2, "{secs}");
        assert!(samples.iter().any(|s| s.abs() > 0.3));
        // Low: a 70-110 Hz tone crosses zero about 2 * 110 * 0.15 = 33 times at most.
        let crossings = samples.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
        assert!(crossings <= 40, "{crossings}");
    }

    #[test]
    fn samples_are_audible_in_range_and_follow_the_volume() {
        for s in Sound::ALL {
            let peak = |v| render(s, v).iter().fold(0.0f32, |p, x| p.max(x.abs()));
            let full = peak(1.0);
            assert!(full > 0.3 && full <= 1.0, "{s:?}: {full}");
            assert!((peak(0.2) - full * 0.2).abs() < 1e-3, "{s:?}");
            assert_eq!(peak(0.0), 0.0, "{s:?}");
        }
    }

    #[test]
    fn no_clicks_at_the_ends_or_in_the_middle() {
        for s in Sound::ALL {
            let samples = render(s, 1.0);
            assert!(samples[0].abs() < 0.01, "{s:?} start");
            assert!(samples[samples.len() - 1].abs() < 0.01, "{s:?} end");
            // The steepest honest slope here is a 2 kHz tone: about 0.26 a sample.
            let step = samples
                .windows(2)
                .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            assert!(step < 0.3, "{s:?}: jump of {step}");
        }
    }

    #[test]
    fn sounds_differ_from_each_other() {
        for (i, a) in Sound::ALL.iter().enumerate() {
            for b in &Sound::ALL[i + 1..] {
                assert_ne!(render(*a, 1.0), render(*b, 1.0), "{a:?} = {b:?}");
            }
        }
    }
}

"""Skipper's voice: a Piper line, pitched up, part machine, on an old patchy signal.

    voice.py MODEL.onnx < text   writes raw s16le mono audio at RATE Hz to stdout
    voice.py --check             runs the self-check

Fillers ("um", "uh") and pauses are spoken only; the bubble keeps the plain text.
"""

import re
import sys

import numpy as np

RATE = 22050
PITCH = 1.22  # higher than the voice's own
rng = np.random.default_rng()


def plan(text, rng):
    """(words, pace, pitch nudge, pause after in s) per spoken phrase.

    Eager: quick phrases, pitch lifting through the line, and now and then a
    restart, as if still working out how to talk ("Remind... remind you at five").
    """
    phrases = [p.strip() for p in re.findall(r"[^,.!?;:]+[,.!?;:]*", text) if re.search(r"\w", p)]
    out = []
    if phrases and rng.random() < 0.35:
        out.append(("Hmm." if text.rstrip().endswith("?") else "Um.", 1.3, 0.97, 0.25))
    long = [i for i, p in enumerate(phrases) if len(p.split()) >= 3]
    redo = rng.choice(long) if long and rng.random() < 0.3 else None
    for i, p in enumerate(phrases):
        lift = 1 + 0.06 * i / max(1, len(phrases) - 1)
        if i == redo:
            out.append((p.split()[0].rstrip(",.!?;:") + "...", 1.15, lift, 0.2))
        pause = {",": 0.2, ";": 0.25, ":": 0.25}.get(p[-1], 0.38) * rng.uniform(0.8, 1.25)
        out.append((p, rng.uniform(0.86, 0.95), lift * rng.uniform(0.99, 1.03), pause))
        if p.endswith(",") and i + 1 < len(phrases) and rng.random() < 0.3:
            out.append(("uh,", 1.15, 0.98, 0.2))
    if out:
        out[-1] = out[-1][:3] + (0.15,)
    return out


def shift(x, pitch, depth=0.03, rate=5, jitter=0.03):
    """Raise the pitch by `pitch`, with a slow wobble and some random drift."""
    n = int(len(x) / pitch * 1.1)
    t = np.arange(n) / RATE
    steps = max(2, int(n / RATE * 18))
    drift = np.interp(np.linspace(0, 1, n), np.linspace(0, 1, steps), rng.uniform(-1, 1, steps))
    pos = np.cumsum(pitch * (1 + depth * np.sin(2 * np.pi * rate * t) + jitter * drift))
    pos = pos[pos < len(x) - 1]
    return np.interp(pos, np.arange(len(x)), x)


def flat(x, size=384, hop=96):
    """Drop the phase so every frame hums at one note: the machine part."""
    w = np.hanning(size)
    y = np.zeros(len(x) + size)
    for i in range(0, len(x) - size, hop):
        y[i:i + size] += np.fft.irfft(np.abs(np.fft.rfft(x[i:i + size] * w)), size) * w
    return y[:len(x)]


def level(x):
    peak = np.abs(x).max()
    return x / peak if peak > 0 else x


def bad_signal(y):
    """Brief fades, the odd stutter, crackle and hiss."""
    y = y.copy()
    n, seconds = len(y), len(y) / RATE
    for _ in range(max(1, round(seconds / 2))):
        d = int(RATE * rng.uniform(0.025, 0.06))
        if n > 2 * d:
            i = rng.integers(0, n - d)
            y[i:i + d] *= 1 - 0.9 * np.sin(np.linspace(0, np.pi, d))
    if seconds > 2:
        size, i = int(RATE * 0.055), int(n * rng.uniform(0.15, 0.9))
        y = np.concatenate([y[:i], y[i:i + size], y[i:]])
    clicks = np.zeros(len(y))
    at = rng.integers(0, len(y), int(len(y) / RATE * 6))
    clicks[at] = rng.uniform(-0.35, 0.35, len(at))
    t = np.arange(len(y)) / RATE
    return y + clicks + rng.normal(0, 0.006, len(y)) * (1 + 0.5 * np.sin(2 * np.pi * 0.7 * t))


def radio(y):
    """Metallic ring and echo, a little grit, and an old speaker's range."""
    t = np.arange(len(y)) / RATE
    y = y * 0.78 + y * np.sin(2 * np.pi * 70 * t) * 0.22
    d = int(RATE * 0.006)
    y[d:] += 0.35 * y[:-d].copy()
    held = np.repeat(y[::2], 2)[:len(y)]
    y = y * 0.7 + np.round(held * 128) / 128 * 0.3
    f = np.fft.rfft(y)
    hz = np.fft.rfftfreq(len(y), 1 / RATE)
    f[(hz < 250) | (hz > 6000)] = 0
    return np.fft.irfft(f, len(y))


def speak(voice, text):
    from piper_tts import SynthesisConfig

    parts = []
    for words, pace, nudge, pause in plan(text, rng):
        cfg = SynthesisConfig(length_scale=PITCH * 0.97 * pace)
        x = np.concatenate([c.audio_float_array for c in voice.synthesize(words, cfg)] or [np.zeros(1)])
        x = level(shift(x, PITCH * nudge))
        parts += [level(flat(x)) * 0.45 + x * 0.55, rng.normal(0, 0.004, int(RATE * pause))]
    if not parts:
        return np.zeros(0)
    return level(radio(bad_signal(level(np.concatenate(parts))))) * 0.9


def check():
    r = np.random.default_rng(1)
    restarts = set()
    for _ in range(200):
        p = plan("Objective logged. I'll remind you at five, then stand down.", r)
        restarts.update(w for w, *_ in p if w.endswith("..."))
        words = [w for w, *_ in p if w not in ("Um.", "uh,") and not w.endswith("...")]
        assert words == ["Objective logged.", "I'll remind you at five,", "then stand down."], p
        assert p[-1][3] == 0.15
        lifts = [n for w, _, n, _ in p if w in words]
        assert lifts[-1] > lifts[0], p  # rises through the line
    assert restarts == {"I'll...", "then..."}, restarts
    assert plan("", r) == [] and plan(" ... ", r) == []
    assert plan("Ready?", np.random.default_rng(0))[-1][0] == "Ready?"
    assert len(bad_signal(np.zeros(RATE * 3))) > RATE * 3
    assert len(radio(np.ones(100))) == 100
    print("ok")


def main():
    if sys.argv[1:] == ["--check"]:
        return check()
    from piper_tts import PiperVoice

    voice = PiperVoice.load(sys.argv[1])
    if voice.config.sample_rate != RATE:
        sys.exit(f"voice runs at {voice.config.sample_rate} Hz, expected {RATE}")
    audio = speak(voice, sys.stdin.read())
    sys.stdout.buffer.write((np.clip(audio, -1, 1) * 32767).astype("<i2").tobytes())


if __name__ == "__main__":
    main()

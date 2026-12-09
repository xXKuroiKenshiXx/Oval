"""Builds the video's own assets into public/: logos, music and sounds.

Everything is synthesized here, so there is no third-party audio to license.
Screen captures go in public/shots/ (see README.md).
"""
import shutil
import wave
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
PUBLIC = Path(__file__).resolve().parent / "public"
RATE = 44100
BEAT = 0.5  # 120 BPM
STOP = 30.0  # the record stops here
END_CARD = 37.0
TOTAL = 42.0
rng = np.random.default_rng(7)


def t(seconds):
    return np.arange(int(seconds * RATE)) / RATE


def add(track, at, sound, gain=1.0):
    i = int(at * RATE)
    n = min(len(sound), len(track) - i)
    if n > 0:
        track[i:i + n] += sound[:n] * gain


def save(name, mono):
    peak = np.max(np.abs(mono)) or 1.0
    data = (mono / max(peak / 0.9, 1.0) * 32767).astype(np.int16)
    with wave.open(str(PUBLIC / name), "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(RATE)
        f.writeframes(data.tobytes())


def tone(freq, seconds, decay, harmonics=(1.0, 0.35, 0.12)):
    x = t(seconds)
    wave_ = sum(a * np.sin(2 * np.pi * freq * (k + 1) * x) for k, a in enumerate(harmonics))
    return wave_ * np.exp(-x * decay) * np.minimum(x / 0.004, 1)


def kick():
    x = t(0.3)
    return np.sin(2 * np.pi * (48 * x + 90 * (1 - np.exp(-x * 30)) / 30)) * np.exp(-x * 11)


def hat():
    x = t(0.06)
    n = rng.standard_normal(len(x))
    return np.diff(n, prepend=0) * np.exp(-x * 70) * 0.5


def clap():
    x = t(0.18)
    return rng.standard_normal(len(x)) * np.exp(-x * 28) * 0.5


def note(semitones):
    return 220.0 * 2 ** (semitones / 12)


def lowpass(x, k):
    return np.convolve(x, np.ones(k) / k, mode="same")


def keys(freq, seconds):
    """Electric piano: a sine bent by its own octave (FM)."""
    x = t(seconds)
    mod = np.sin(2 * np.pi * freq * 2 * x) * 1.6 * np.exp(-x * 7)
    return np.sin(2 * np.pi * freq * x + mod) * np.exp(-x * 5) * np.minimum(x / 0.003, 1)


def pluck_bass(freq, seconds):
    x = t(seconds)
    saw = 2 * ((freq * x) % 1) - 1
    bright = np.exp(-x * 22)
    body = saw * bright + lowpass(saw, 60) * (1 - bright) * 2.2
    return body * np.minimum(x / 0.002, 1) * np.minimum((seconds - x) / 0.02, 1)


def snap():
    x = t(0.1)
    n = rng.standard_normal(len(x))
    return (n - lowpass(n, 6)) * np.exp(-x * 55)


def music():
    """Funk groove, 120 BPM, swung sixteenths: Em7 - A7."""
    track = np.zeros(int(STOP * RATE))
    step = BEAT / 4
    chords = [(10, 14, 17, 22), (13, 16, 19, 22)]  # over A=220: Em7, A7
    roots = [-17, -12]  # E, A
    # sixteenth positions in one bar -> semitones above the root
    line = {0: 0, 3: 0, 4: 12, 7: 10, 10: 0, 11: 3, 13: 5, 14: 7}
    for bar in range(int(STOP / (4 * BEAT))):
        chord, root = chords[bar % 2], roots[bar % 2]
        for i in range(16):
            at = bar * 4 * BEAT + i * step + (step * 0.22 if i % 2 else 0)
            if i in line:
                add(track, at, pluck_bass(note(root + line[i] - 12), step * 1.7), 0.2)
            if bar >= 1 and i % 4 == 0:
                add(track, at, kick(), 0.75)
            if bar >= 1 and i in (4, 12):
                add(track, at, clap(), 0.4)
                add(track, at, snap(), 0.2)
            add(track, at, hat(), (0.3, 0.1, 0.18, 0.1)[i % 4] if bar >= 2 else 0.08)
            if i in (2, 6, 9, 14):  # off-beat chord stabs
                for s_ in chord:
                    add(track, at, keys(note(s_), 0.3), 0.065)
        if bar >= 4 and bar % 2 == 0:  # a short answer on top, every other bar
            for k, (i, s_) in enumerate(((0, 29), (3, 26), (6, 22), (8, 24), (11, 22))):
                add(track, bar * 4 * BEAT + i * step, keys(note(s_), 0.4), 0.09)
    return track


def tape_stop(track, seconds=0.9):
    """The record slows to a halt over the last `seconds` of the track."""
    n = int(seconds * RATE)
    head, tail = track[:-n], track[-n:]
    speed = np.linspace(1.0, 0.0, n) ** 1.4
    pos = np.clip(np.cumsum(speed), 0, n - 1)
    return np.concatenate([head, np.interp(pos, np.arange(n), tail)])


def scratch():
    out = np.zeros(int(0.55 * RATE))
    for at, dur, hi, lo in ((0.0, 0.16, 1400, 300), (0.18, 0.12, 300, 1100), (0.32, 0.22, 1200, 90)):
        x = t(dur)
        f = np.linspace(hi, lo, len(x))
        body = np.sin(2 * np.pi * np.cumsum(f) / RATE)
        grit = rng.standard_normal(len(x)) * np.abs(body)
        add(out, at, (body * 0.5 + grit * 0.5) * np.sin(np.pi * x / dur) ** 0.5)
    return out


def whoosh():
    x = t(0.7)
    n = rng.standard_normal(len(x))
    k = 24
    smooth = np.convolve(n, np.ones(k) / k, mode="same")
    return smooth * np.sin(np.pi * x / 0.7) ** 3 * 3


def chime():
    out = np.zeros(int(1.4 * RATE))
    for i, s in enumerate((12, 19, 24, 31)):
        add(out, i * 0.07, tone(note(s), 1.1, 4, (1.0, 0.2)), 0.35)
    return out


def boom():
    x = t(1.1)
    low = np.sin(2 * np.pi * (38 * x + 130 * (1 - np.exp(-x * 14)) / 14)) * np.exp(-x * 4.5)
    crack = rng.standard_normal(len(x)) * np.exp(-x * 38) * 0.7
    return np.tanh((low * 1.8 + crack))


def riser():
    x = t(0.75)
    n = rng.standard_normal(len(x))
    tone_ = np.sin(2 * np.pi * np.cumsum(np.linspace(200, 1500, len(x))) / RATE)
    return (n - lowpass(n, 10) + tone_ * 0.6) * (x / 0.75) ** 2.5


def knock():
    x = t(0.12)
    body = np.sin(2 * np.pi * 190 * x) + 0.6 * np.sin(2 * np.pi * 470 * x)
    return (body + rng.standard_normal(len(x)) * np.exp(-x * 180)) * np.exp(-x * 45) * 0.6


def pop():
    x = t(0.14)
    return np.sin(2 * np.pi * np.cumsum(np.linspace(700, 180, len(x))) / RATE) * np.exp(-x * 24)


if __name__ == "__main__":
    PUBLIC.mkdir(exist_ok=True)
    save("music.wav", tape_stop(music()))
    for name, sound in (("scratch", scratch()), ("whoosh", whoosh()), ("chime", chime()), ("knock", knock()), ("pop", pop()), ("boom", boom()), ("riser", riser())):
        save(f"{name}.wav", sound)
    # outro: a small pad under the end card
    outro = np.zeros(int((TOTAL - END_CARD) * RATE))
    for s in (0, 7, 12, 16):
        add(outro, 0, tone(note(s), 5, 0.7, (1.0, 0.15)), 0.18)
    save("outro.wav", outro)
    shutil.copy(ROOT / "docs" / "logo-0.5.png", PUBLIC / "logo-old.png")
    shutil.copy(ROOT / "icons" / "icon.png", PUBLIC / "logo-new.png")
    shutil.copy(ROOT / "icons" / "circle.png", PUBLIC / "logo-circle.png")
    print("assets ->", PUBLIC)

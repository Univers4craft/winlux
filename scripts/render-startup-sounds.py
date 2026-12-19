#!/usr/bin/python3
"""Startup sound candidates for Winlux, synthesized here from scratch.

No sample, loop or preset from anyone else: every sound is built from sine
partials, filtered noise and a small home-made reverb, with the standard
library only (no NumPy needed).

    python3 scripts/render-startup-sounds.py OUTPUT_DIR [NAME ...]

writes OUTPUT_DIR/<name>.wav (PCM 16-bit stereo, 44 100 Hz) for each
candidate. damien chose "eveil" on 19/12/2026 (#605): it is the only one
converted and versioned in assets/sounds/startup/; the others stay here as
alternatives.

    ffmpeg -i NAME.wav -c:a libvorbis -q:a 6 assets/sounds/startup/NAME.ogg

Nothing is ever played by this script.
"""
from pathlib import Path
import array
import math
import random
import sys
import wave

RATE = 44100
TAU = 2 * math.pi


def hz(note):
    """'A4' style note name -> frequency (equal temperament, A4 = 440 Hz)."""
    names = {"C": -9, "D": -7, "E": -5, "F": -4, "G": -2, "A": 0, "B": 2}
    semis = names[note[0]]
    rest = note[1:]
    if rest.startswith("#"):
        semis, rest = semis + 1, rest[1:]
    elif rest.startswith("b"):
        semis, rest = semis - 1, rest[1:]
    return 440.0 * 2 ** ((semis + 12 * (int(rest) - 4)) / 12)


class Mix:
    def __init__(self, seconds):
        self.n = int(seconds * RATE)
        self.left = [0.0] * self.n
        self.right = [0.0] * self.n

    def add(self, start, samples, pan=0.0, gain=1.0):
        """Adds a mono signal at `start` seconds, equal-power pan in [-1, 1]."""
        angle = (pan + 1) * math.pi / 4
        gl, gr = math.cos(angle) * gain, math.sin(angle) * gain
        offset = int(start * RATE)
        left, right = self.left, self.right
        for i, value in enumerate(samples):
            j = offset + i
            if j >= self.n:
                break
            left[j] += value * gl
            right[j] += value * gr


def tone(freq, length, partials, attack=0.005, release=None, vibrato=0.0, detune_cents=0.0):
    """Additive voice. partials: (ratio, amplitude, decay per second; 0 = held).

    attack: linear-ish rise (raised sine). release: (start, end) of a final
    raised-cosine fade, in seconds, or None for none.
    """
    n = int(length * RATE)
    out = [0.0] * n
    base = freq * 2 ** (detune_cents / 1200)
    for ratio, amp, decay in partials:
        f = base * ratio
        if f >= RATE / 2.2:
            continue
        phase = random.random() * TAU
        step = TAU * f / RATE
        k = math.exp(-decay / RATE) if decay else 1.0
        level = amp
        vib_step = TAU * 5.1 / RATE
        for i in range(n):
            if vibrato:
                phase += step * (1 + vibrato * math.sin(vib_step * i))
            else:
                phase += step
            out[i] += level * math.sin(phase)
            level *= k
    a = max(1, int(attack * RATE))
    for i in range(min(a, n)):
        out[i] *= 0.5 - 0.5 * math.cos(math.pi * i / a)
    if release:
        r0, r1 = int(release[0] * RATE), min(n, int(release[1] * RATE))
        span = max(1, r1 - r0)
        for i in range(r0, n):
            out[i] *= 0.5 + 0.5 * math.cos(math.pi * min(1.0, (i - r0) / span))
    return out


def noise(length, low, high, envelope):
    """Soft band of noise between two one-pole filters; envelope(t) -> gain."""
    n = int(length * RATE)
    a_hi = math.exp(-TAU * high / RATE)
    a_lo = math.exp(-TAU * low / RATE)
    lp = lp2 = hp_state = 0.0
    out = [0.0] * n
    for i in range(n):
        x = random.uniform(-1, 1)
        lp = (1 - a_hi) * x + a_hi * lp
        lp2 = (1 - a_hi) * lp + a_hi * lp2
        hp_state = (1 - a_lo) * lp2 + a_lo * hp_state
        out[i] = (lp2 - hp_state) * envelope(i / RATE)
    return out


def bell(freq, length, amp=1.0):
    return tone(freq, length, [(1, amp, 1.6), (2.0, amp * 0.18, 3.5), (3.0, amp * 0.08, 5.0),
                               (4.07, amp * 0.05, 7.0)], attack=0.004)


def glass(freq, length, amp=1.0):
    return tone(freq, length, [(1, amp, 2.2), (2.76, amp * 0.22, 5.0), (5.4, amp * 0.09, 9.0),
                               (8.93, amp * 0.04, 14.0)], attack=0.002)


def pad(freq, length, attack, release, amp=1.0, bright=6, detune=5.0, vibrato=0.0015):
    """Warm pad: soft saw-like spectrum (1/n^2), two detuned voices."""
    partials = [(h, amp / h ** 2, 0.0) for h in range(1, bright + 1)]
    a = tone(freq, length, partials, attack, release, vibrato, +detune)
    b = tone(freq, length, partials, attack, release, vibrato, -detune)
    return [x + y for x, y in zip(a, b)]


def mallet(freq, length, amp=1.0):
    """Wooden bar: fundamental, 4th partial (tuned bar) and a tiny click."""
    return tone(freq, length, [(1, amp, 3.2), (3.98, amp * 0.22, 14.0), (9.2, amp * 0.05, 40.0)], attack=0.0015)


def delay_pingpong(mix, seconds, feedback, wet):
    d = int(seconds * RATE)
    left, right = mix.left[:], mix.right[:]
    for i in range(d, mix.n):
        left[i] += feedback * right[i - d]
        right[i] += feedback * left[i - d]
    for i in range(mix.n):
        mix.left[i] = mix.left[i] * (1 - wet) + left[i] * wet
        mix.right[i] = mix.right[i] * (1 - wet) + right[i] * wet


def reverb(mix, wet=0.3, room=0.84, damp=0.3):
    """Small Schroeder-type reverb (parallel combs, then all-passes)."""
    def channel(signal, spread):
        combs = [1116, 1188, 1277, 1356]
        allpasses = [556, 441]
        out = [0.0] * len(signal)
        for size in combs:
            size += spread
            buf = [0.0] * size
            idx = 0
            store = 0.0
            for i, x in enumerate(signal):
                y = buf[idx]
                store = y * (1 - damp) + store * damp
                buf[idx] = x * 0.015 + store * room
                idx = idx + 1 if idx + 1 < size else 0
                out[i] += y
        for size in allpasses:
            size += spread
            buf = [0.0] * size
            idx = 0
            for i, x in enumerate(out):
                b = buf[idx]
                buf[idx] = x + b * 0.5
                out[i] = b - x
                idx = idx + 1 if idx + 1 < size else 0
        return out
    wl = channel(mix.left, 0)
    wr = channel(mix.right, 23)
    for i in range(mix.n):
        mix.left[i] = mix.left[i] * (1 - wet * 0.5) + wl[i] * wet
        mix.right[i] = mix.right[i] * (1 - wet * 0.5) + wr[i] * wet


def finish(mix, path, target_rms_db=-21.0, peak=0.70, fade=0.6):
    """Gentle tail fade, loudness match across candidates, 16-bit WAV."""
    f0 = mix.n - int(fade * RATE)
    for i in range(f0, mix.n):
        g = 0.5 + 0.5 * math.cos(math.pi * (i - f0) / (mix.n - f0))
        mix.left[i] *= g
        mix.right[i] *= g
    energy = [l * l + r * r for l, r in zip(mix.left, mix.right)]
    loudest = sorted(energy, reverse=True)[: mix.n // 3]  # active part only
    rms = math.sqrt(sum(loudest) / (2 * len(loudest)))
    top = max(max(map(abs, mix.left)), max(map(abs, mix.right)))
    gain = min(10 ** (target_rms_db / 20) / rms, peak / top)
    data = array.array("h")
    for l, r in zip(mix.left, mix.right):
        data.append(max(-32767, min(32767, int(l * gain * 32767))))
        data.append(max(-32767, min(32767, int(r * gain * 32767))))
    if sys.byteorder == "big":
        data.byteswap()
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(data.tobytes())


# ── Candidates ──────────────────────────────────────────────────────────────

def eveil():
    """Warm swell: a Cmaj9 pad opens, three soft bells rise on top."""
    m = Mix(5.0)
    for note, pan in (("C3", 0), ("G3", -0.3), ("E4", 0.3), ("B4", -0.45), ("D5", 0.45)):
        m.add(0, pad(hz(note), 5.0, attack=1.1, release=(2.4, 4.6), amp=0.22, bright=6), pan)
    for start, note, pan in ((0.55, "E5", -0.35), (0.85, "G5", 0.35), (1.15, "D6", 0.0)):
        m.add(start, bell(hz(note), 3.6, 0.32), pan)
    reverb(m, wet=0.38)
    return m


def givre():
    """Crystalline: a quick pentatonic glass arpeggio over a quiet fifth."""
    m = Mix(4.0)
    for note in ("A3", "E4"):
        m.add(0, tone(hz(note), 3.6, [(1, 0.25, 0), (2, 0.05, 0)], attack=0.5, release=(1.6, 3.6)))
    for k, note in enumerate(("D5", "E5", "A5", "B5", "E6")):
        m.add(0.12 + 0.085 * k, glass(hz(note), 2.6, 0.5 - 0.04 * k), -0.6 if k % 2 == 0 else 0.6)
    delay_pingpong(m, 0.255, 0.33, 0.35)
    reverb(m, wet=0.42)
    return m


def lever_du_jour():
    """Cinematic: Fadd9 opens, resolves to a brighter C, a high G answers."""
    m = Mix(5.6)
    for note, pan in (("F2", 0), ("C3", -0.2), ("A3", 0.25), ("G4", -0.35), ("C5", 0.35)):
        m.add(0, pad(hz(note), 2.9, attack=0.7, release=(1.9, 2.9), amp=0.2, bright=5), pan)
    for note, pan in (("C2", 0), ("G2", -0.2), ("E3", 0.25), ("D4", -0.35), ("G4", 0.35), ("E5", 0.0)):
        m.add(1.7, pad(hz(note), 3.9, attack=0.8, release=(2.0, 3.9), amp=0.2, bright=8), pan)
    m.add(2.25, bell(hz("G5"), 3.0, 0.22), 0.2)
    m.add(2.25, bell(hz("G6"), 2.4, 0.06), -0.2)
    reverb(m, wet=0.4)
    return m


def bois_flotte():
    """Playful and warm: a four-note wooden motif landing on a soft chord."""
    m = Mix(3.0)
    for start, note, pan in ((0.0, "G4", -0.3), (0.14, "C5", 0.1), (0.28, "D5", 0.3), (0.42, "G5", -0.1)):
        m.add(start, mallet(hz(note), 1.6, 0.55), pan)
    for note, pan in (("C4", -0.25), ("E5", 0.25), ("C5", 0.0)):
        m.add(0.7, mallet(hz(note), 2.2, 0.42), pan)
    m.add(0.7, tone(hz("C3"), 2.2, [(1, 0.25, 1.2), (2, 0.05, 2.0)], attack=0.03))
    reverb(m, wet=0.28, room=0.8)
    return m


def souffle():
    """Minimal and calm: a breath of air, a pure fifth, one high glint."""
    m = Mix(4.2)
    m.add(0, noise(3.8, 500, 2600, lambda t: 0.5 * math.sin(math.pi * min(1, t / 3.8)) ** 2))
    for note, pan in (("A3", -0.2), ("E4", 0.2)):
        m.add(0.15, tone(hz(note), 3.8, [(1, 0.35, 0), (2, 0.04, 0)], attack=0.9, release=(1.5, 3.8)), pan)
    m.add(1.0, tone(hz("A5"), 2.8, [(1, 0.14, 0.9), (2, 0.02, 2.0)], attack=0.25), 0.3)
    m.add(1.35, tone(hz("E6"), 2.4, [(1, 0.07, 1.2)], attack=0.2), -0.3)
    reverb(m, wet=0.45, room=0.88)
    return m


CANDIDATES = {
    "eveil": eveil,
    "givre": givre,
    "lever-du-jour": lever_du_jour,
    "bois-flotte": bois_flotte,
    "souffle": souffle,
}


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    names = sys.argv[2:] or list(CANDIDATES)
    for name in names:
        random.seed(name)  # same file every time
        finish(CANDIDATES[name](), out / f"{name}.wav")
        print(out / f"{name}.wav")


if __name__ == "__main__":
    main()

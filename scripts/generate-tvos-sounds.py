#!/usr/bin/env python3
"""Generate cohesive tvOS 27 Liquid Glass UI sound effects (48 kHz, 16-bit mono WAV).

Zero external dependencies (Python 3 stdlib only).
"""

from __future__ import annotations

import math
import random
import struct
import wave
from pathlib import Path

SR = 48_000
OUT_DIR = Path(__file__).resolve().parent.parent / "app" / "src" / "main" / "res" / "raw"


def cos_attack(t: float, attack_s: float) -> float:
    if t < 0.0:
        return 0.0
    if attack_s <= 0.0 or t >= attack_s:
        return 1.0
    return 0.5 * (1.0 - math.cos(math.pi * t / attack_s))


def biquad_filter(samples: list[float], b0: float, b1: float, b2: float, a0: float, a1: float, a2: float) -> list[float]:
    inv_a0 = 1.0 / a0
    nb0, nb1, nb2 = b0 * inv_a0, b1 * inv_a0, b2 * inv_a0
    na1, na2 = a1 * inv_a0, a2 * inv_a0
    x1 = x2 = y1 = y2 = 0.0
    out = [0.0] * len(samples)
    for i, x0 in enumerate(samples):
        y0 = nb0 * x0 + nb1 * x1 + nb2 * x2 - na1 * y1 - na2 * y2
        out[i] = y0
        x2, x1 = x1, x0
        y2, y1 = y1, y0
    return out


def bandpass(samples: list[float], freq_hz: float, q: float) -> list[float]:
    w0 = 2.0 * math.pi * freq_hz / SR
    alpha = math.sin(w0) / (2.0 * q)
    cos_w0 = math.cos(w0)
    return biquad_filter(samples, alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)


def lowpass(samples: list[float], freq_hz: float, q: float = 0.70710678) -> list[float]:
    w0 = 2.0 * math.pi * freq_hz / SR
    alpha = math.sin(w0) / (2.0 * q)
    cos_w0 = math.cos(w0)
    one_minus_cos = 1.0 - cos_w0
    return biquad_filter(
        samples,
        one_minus_cos * 0.5,
        one_minus_cos,
        one_minus_cos * 0.5,
        1.0 + alpha,
        -2.0 * cos_w0,
        1.0 - alpha,
    )


def dc_block(samples: list[float], r: float = 0.995) -> list[float]:
    out = [0.0] * len(samples)
    prev_x = 0.0
    prev_y = 0.0
    for i, x in enumerate(samples):
        y = x - prev_x + r * prev_y
        out[i] = y
        prev_x = x
        prev_y = y
    return out


def normalize_peak(samples: list[float], target_peak: float) -> list[float]:
    peak = max((abs(s) for s in samples), default=0.0)
    if peak <= 1e-12:
        return samples
    scale = target_peak / peak
    return [s * scale for s in samples]


def fade_out_cosine(samples: list[float], fade_ms: float = 4.0) -> list[float]:
    n = len(samples)
    fade_n = min(n, int(SR * fade_ms / 1000.0))
    if fade_n <= 0:
        return samples
    out = list(samples)
    start = n - fade_n
    for i in range(fade_n):
        frac = i / (fade_n - 1) if fade_n > 1 else 1.0
        out[start + i] *= 0.5 * (1.0 + math.cos(math.pi * frac))
    return out


def glide_sine(
    n: int,
    f_start: float,
    f_end: float,
    tau_pitch_s: float,
    tau_amp_s: float,
    amp: float,
    t_start_s: float = 0.0,
    attack_s: float = 0.0006,
) -> list[float]:
    out = [0.0] * n
    phase = 0.0
    two_pi_dt = 2.0 * math.pi / SR
    for i in range(n):
        t = i / SR - t_start_s
        if t < 0.0:
            continue
        env = cos_attack(t, attack_s) * math.exp(-t / tau_amp_s)
        freq = f_end + (f_start - f_end) * math.exp(-t / tau_pitch_s) if tau_pitch_s > 0.0 else f_start
        phase += two_pi_dt * freq
        out[i] = amp * env * math.sin(phase)
    return out


def pure_sine(
    n: int,
    freq_hz: float,
    tau_amp_s: float,
    amp: float,
    t_start_s: float = 0.0,
    attack_s: float = 0.0006,
) -> list[float]:
    return glide_sine(n, freq_hz, freq_hz, 0.0, tau_amp_s, amp, t_start_s=t_start_s, attack_s=attack_s)


def filtered_noise_burst(
    n: int,
    rng: random.Random,
    tau_s: float,
    freq_hz: float,
    mode: str,
    q: float,
    amp: float,
    t_start_s: float = 0.0,
    attack_s: float = 0.00025,
) -> list[float]:
    raw = [0.0] * n
    for i in range(n):
        t = i / SR - t_start_s
        if t < 0.0:
            continue
        env = cos_attack(t, attack_s) * math.exp(-t / tau_s)
        raw[i] = (rng.random() * 2.0 - 1.0) * env
    if mode == "bp":
        filtered = bandpass(raw, freq_hz, q)
    elif mode == "lp":
        filtered = lowpass(raw, freq_hz, q)
    else:
        raise ValueError(f"Unsupported filter mode: {mode}")
    return normalize_peak(filtered, amp)


def mix(n: int, *tracks: list[float]) -> list[float]:
    out = [0.0] * n
    for track in tracks:
        for i in range(n):
            out[i] += track[i]
    return out


def finalize(samples: list[float], target_peak: float, fade_ms: float = 4.0) -> list[float]:
    cleaned = dc_block(samples)
    faded = fade_out_cosine(cleaned, fade_ms=fade_ms)
    normalized = normalize_peak(faded, target_peak)
    # Ensure exact zero endpoints after normalization.
    normalized[-1] = 0.0
    return normalized


def make_tick(seed: int = 101) -> list[float]:
    """focus_change_app_icon — crisp-warm Apple TV tile tap with subtle glass sheen (~40 ms)."""
    n = int(SR * 0.040)
    rng = random.Random(seed)
    noise = filtered_noise_burst(n, rng, tau_s=0.0012, freq_hz=2600.0, mode="bp", q=1.8, amp=0.24)
    body = glide_sine(n, f_start=1080.0, f_end=720.0, tau_pitch_s=0.0040, tau_amp_s=0.0055, amp=0.68, attack_s=0.0006)
    glass = pure_sine(n, freq_hz=2150.0, tau_amp_s=0.0028, amp=0.18, attack_s=0.0004)
    mass = pure_sine(n, freq_hz=340.0, tau_amp_s=0.0060, amp=0.14, attack_s=0.0007)
    return finalize(mix(n, noise, body, glass, mass), target_peak=0.85)


def make_tick_small(seed: int = 202) -> list[float]:
    """focus_change_small — lighter, tighter micro-tick for compact UI controls (~30 ms)."""
    n = int(SR * 0.030)
    rng = random.Random(seed)
    noise = filtered_noise_burst(n, rng, tau_s=0.0009, freq_hz=3400.0, mode="bp", q=2.0, amp=0.22)
    body = glide_sine(n, f_start=1580.0, f_end=1120.0, tau_pitch_s=0.0030, tau_amp_s=0.0038, amp=0.68, attack_s=0.0004)
    glass = pure_sine(n, freq_hz=2950.0, tau_amp_s=0.0020, amp=0.14, attack_s=0.0003)
    return finalize(mix(n, noise, body, glass), target_peak=0.78)


def make_click(seed: int = 303) -> list[float]:
    """select — crisp, affirmative tactile click with warm confirmation body (~50 ms)."""
    n = int(SR * 0.050)
    rng = random.Random(seed)
    snap_noise = filtered_noise_burst(n, rng, tau_s=0.0014, freq_hz=2400.0, mode="bp", q=1.6, amp=0.28)
    snap_body = glide_sine(n, f_start=1480.0, f_end=960.0, tau_pitch_s=0.0038, tau_amp_s=0.0050, amp=0.62, attack_s=0.0005)
    confirm_low = pure_sine(n, freq_hz=680.0, tau_amp_s=0.0090, amp=0.42, t_start_s=0.0035, attack_s=0.0012)
    confirm_hi = pure_sine(n, freq_hz=1360.0, tau_amp_s=0.0060, amp=0.18, t_start_s=0.0035, attack_s=0.0010)
    return finalize(mix(n, snap_noise, snap_body, confirm_low, confirm_hi), target_peak=0.88)


def make_open(seed: int = 404) -> list[float]:
    """launch_app — clean, expansive Liquid Glass confirmation cue (~120 ms)."""
    n = int(SR * 0.120)
    rng = random.Random(seed)
    onset_noise = filtered_noise_burst(n, rng, tau_s=0.0013, freq_hz=2500.0, mode="bp", q=1.7, amp=0.20)
    onset_body = glide_sine(n, f_start=1350.0, f_end=880.0, tau_pitch_s=0.0042, tau_amp_s=0.0050, amp=0.48, attack_s=0.0005)
    warm_root = pure_sine(n, freq_hz=587.33, tau_amp_s=0.0240, amp=0.34, t_start_s=0.0060, attack_s=0.0030)
    warm_fifth = pure_sine(n, freq_hz=880.00, tau_amp_s=0.0260, amp=0.24, t_start_s=0.0140, attack_s=0.0040)
    airy_over = pure_sine(n, freq_hz=1760.00, tau_amp_s=0.0140, amp=0.07, t_start_s=0.0140, attack_s=0.0035)
    return finalize(mix(n, onset_noise, onset_body, warm_root, warm_fifth, airy_over), target_peak=0.90)


def make_push(seed: int = 505) -> list[float]:
    """navigation_push — subtle airy ascending glass pop for forward panels (~72 ms)."""
    n = int(SR * 0.072)
    rng = random.Random(seed)
    noise = filtered_noise_burst(n, rng, tau_s=0.0015, freq_hz=2800.0, mode="bp", q=1.5, amp=0.16)
    glide = glide_sine(n, f_start=620.0, f_end=940.0, tau_pitch_s=0.0100, tau_amp_s=0.0120, amp=0.55, attack_s=0.0020)
    glass = pure_sine(n, freq_hz=1880.0, tau_amp_s=0.0070, amp=0.12, attack_s=0.0015)
    return finalize(mix(n, noise, glide, glass), target_peak=0.82)


def make_back(seed: int = 606) -> list[float]:
    """navigation_pop — soft retractive descending mirror of push (~72 ms)."""
    n = int(SR * 0.072)
    rng = random.Random(seed)
    noise = filtered_noise_burst(n, rng, tau_s=0.0016, freq_hz=1600.0, mode="bp", q=1.4, amp=0.12)
    glide = glide_sine(n, f_start=820.0, f_end=460.0, tau_pitch_s=0.0120, tau_amp_s=0.0130, amp=0.58, attack_s=0.0020)
    cushion = pure_sine(n, freq_hz=310.0, tau_amp_s=0.0110, amp=0.18, attack_s=0.0020)
    return finalize(mix(n, noise, glide, cushion), target_peak=0.82)


def make_bump(seed: int = 707) -> list[float]:
    """limit_reached — soft dull low-frequency muted bumper thud (~55 ms)."""
    n = int(SR * 0.055)
    rng = random.Random(seed)
    noise = filtered_noise_burst(n, rng, tau_s=0.0020, freq_hz=750.0, mode="lp", q=0.7071, amp=0.12)
    thud = glide_sine(n, f_start=290.0, f_end=165.0, tau_pitch_s=0.0080, tau_amp_s=0.0110, amp=0.70, attack_s=0.0015)
    harm2 = glide_sine(n, f_start=460.0, f_end=280.0, tau_pitch_s=0.0060, tau_amp_s=0.0050, amp=0.15, attack_s=0.0012)
    return finalize(mix(n, noise, thud, harm2), target_peak=0.78)


def write_wav(path: Path, samples: list[float]) -> None:
    pcm = bytearray(len(samples) * 2)
    for i, s in enumerate(samples):
        clamped = max(-1.0, min(1.0, s))
        val = int(round(clamped * 32767.0))
        struct.pack_into("<h", pcm, i * 2, val)
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(bytes(pcm))


def verify_wav(path: Path) -> None:
    with wave.open(str(path), "rb") as wf:
        assert wf.getframerate() == SR, f"{path.name}: bad sample rate {wf.getframerate()}"
        assert wf.getnchannels() == 1, f"{path.name}: bad channels {wf.getnchannels()}"
        assert wf.getsampwidth() == 2, f"{path.name}: bad sample width {wf.getsampwidth()}"
        n = wf.getnframes()
        raw = wf.readframes(n)
    samples = [x / 32768.0 for x in struct.unpack(f"<{n}h", raw)]
    mean = sum(samples) / n
    peak = max(abs(x) for x in samples)
    first = samples[0]
    last = samples[-1]
    assert abs(mean) < 0.002, f"{path.name}: DC offset too high: {mean:.5f}"
    assert 0.70 <= peak <= 0.95, f"{path.name}: peak out of range: {peak:.3f}"
    assert abs(first) < 0.01, f"{path.name}: non-zero start: {first:.5f}"
    assert abs(last) < 0.01, f"{path.name}: non-zero end: {last:.5f}"

    # Check tail envelope (5 ms bins) for late glitch spikes after main onset/bloom.
    bin_size = int(SR * 0.005)
    bins = [
        max(abs(x) for x in samples[i : i + bin_size])
        for i in range(0, n, bin_size)
    ]
    onset_bins = 5 if path.name == "open.wav" else 1
    peak_bin = max(range(min(onset_bins, len(bins))), key=lambda i: bins[i])
    decay_start = max(peak_bin + 1, onset_bins)
    for i in range(decay_start, len(bins)):
        # Allow tiny rounding tolerance of 0.015 on monotonically decaying tail.
        assert bins[i] <= bins[i - 1] + 0.015, (
            f"{path.name}: tail spike at bin {i} ({i*5}ms): {bins[i-1]:.3f} -> {bins[i]:.3f}"
        )

    env_str = ", ".join(f"{b:.2f}" for b in bins)
    print(
        f"{path.name:15s} {n/SR*1000:5.1f}ms  peak={peak:.3f}  mean={mean:+.5f}  "
        f"first={first:+.4f}  last={last:+.4f}  env(5ms)=[{env_str}]"
    )


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    assets = {
        "tick.wav": make_tick(),
        "tick_small.wav": make_tick_small(),
        "click.wav": make_click(),
        "open.wav": make_open(),
        "push.wav": make_push(),
        "back.wav": make_back(),
        "bump.wav": make_bump(),
    }
    for name, samples in assets.items():
        path = OUT_DIR / name
        write_wav(path, samples)
        verify_wav(path)


if __name__ == "__main__":
    main()

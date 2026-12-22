"""Offline diagnostic for the bounded room fixture. No playback authority."""
import numpy as np
from scipy.signal import correlate, resample_poly


def peak(reference, observed):
    # Search only full overlaps. Score the strongest absolute cross-product
    # against the energy of that same interval, including either polarity.
    cross = abs(correlate(observed, reference, mode='valid', method='fft'))
    lag = int(cross.argmax())
    window = observed[lag:lag + len(reference)]
    scale = np.sqrt((reference @ reference) * (window @ window))
    return (float(cross[lag] / scale) if scale else 0.0), lag


def compare_return(rendered, recorded):
    """Return forward and reversed scores and lag in 16 kHz capture frames."""
    if not rendered or not recorded or len(rendered) > 1323000 or len(recorded) > 120 * 3200:
        return None
    if len(rendered) % 2 or len(recorded) % 2:
        return None
    observed = np.frombuffer(recorded, '<i2').astype(float)
    if len(rendered) // 2 * 320 > len(observed) * 441:
        return None
    reference = resample_poly(np.frombuffer(rendered, '<i2').astype(float), 320, 441)
    forward, lag = peak(reference, observed)
    reverse, _ = peak(reference[::-1], observed)
    return forward, reverse, lag


def active_span(rendered):
    """Half-open 10 ms activity envelope in 16 kHz reference frames."""
    if not rendered or len(rendered) % 2 or len(rendered) > 1323000:
        return None
    samples = resample_poly(np.frombuffer(rendered, '<i2').astype(float), 320, 441)
    energy = np.add.reduceat(samples * samples, np.arange(0, len(samples), 160))
    # One thousandth of peak block energy is -30 dB. Exclude model padding.
    active = np.flatnonzero(energy > energy.max() * 0.001)
    if not len(active):
        return None
    return int(active[0]) * 160, min(len(samples), (int(active[-1]) + 1) * 160)


def response_frames(cue, captured, reply, reply_match, reply_start):
    """Estimate two intervals from the last supplied input packet boundary.

    reply_start is the start of the reply search window relative to that
    boundary. Both intervals use the same physical microphone sample clock.
    """
    prompt_match = compare_return(cue, captured)
    if prompt_match is None or reply_match is None or reply_start < 0:
        return None
    if any(fwd <= rev for fwd, rev, _ in (prompt_match, reply_match)):
        return None
    prompt_span, reply_span = active_span(cue), active_span(reply)
    if prompt_span is None or reply_span is None:
        return None
    tail = len(captured) // 2 - prompt_match[2] - prompt_span[1]
    onset = reply_start + reply_match[2] + reply_span[0]
    if tail < 0 or onset < 0:
        return None
    return tail, onset

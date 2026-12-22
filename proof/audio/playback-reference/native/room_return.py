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


def cue_scores(cue, captured):
    """Compare thirds of one aligned active cue. Never search for each part separately."""
    match = compare_return(cue, captured)
    span = active_span(cue)
    if match is None or span is None or match[0] <= match[1] or span[1] - span[0] < 3:
        return None
    source = resample_poly(np.frombuffer(cue, '<i2').astype(float), 320, 441)
    room = np.frombuffer(captured, '<i2').astype(float)[match[2]:]
    scores = []
    for indices in np.array_split(np.arange(*span), 3):
        a, b = source[indices], room[indices]
        scale = np.sqrt((a @ a) * (b @ b))
        scores.append(round(float(abs(a @ b) / scale), 3) if scale else 0.0)
    return scores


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


def verify_response_clock():
    """Check lag, padding and invalid evidence before opening the microphone."""
    rng = np.random.default_rng(123)

    def signal():
        data = rng.integers(-14000, 14000, 4410, dtype='<i2')
        # Keep the resampler transient inside the active bins.
        data[:80] = data[-80:] = 0
        return np.pad(data, (441, 882)).tobytes()

    def recorded(source, before, after):
        samples = resample_poly(np.frombuffer(source, '<i2').astype(float), 320, 441)
        return np.pad(np.rint(samples).astype('<i2'), (before, after)).tobytes()

    cue, reply = signal(), signal()
    captured = recorded(cue, 113, 1600)
    match = compare_return(reply, recorded(reply, 241, 500))
    # The prompt ends with 40 ms padding and 100 ms post-roll. The
    # answer starts 200 ms later plus transport lag and 20 ms padding.
    assert response_frames(cue, captured, reply, match, 3200) == (2240, 3761)
    for invalid in (None, (0.1, 0.2, 241), (0., 0., 0)):
        assert response_frames(cue, captured, reply, invalid, 3200) is None
    assert response_frames(cue, captured, reply, match, -1) is None
    assert response_frames(cue, captured[:500], reply, match, 0) is None
    assert active_span(bytes(882)) is None

    assert cue_scores(cue, captured) == [1.0, 1.0, 1.0]
    assert cue_scores(cue, captured[:500]) is None
    assert cue_scores(cue, bytes(len(captured))) is None
    start, stop = active_span(cue)
    clipped = bytearray(captured)
    boundary = 2 * (113 + start + (stop - start + 2) // 3)
    clipped[:boundary] = bytes(boundary)
    assert cue_scores(cue, clipped) == [0.0, 1.0, 1.0]

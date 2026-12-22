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

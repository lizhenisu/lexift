"""Separate spectral windows on the two sides of one recorded pause."""
import numpy as np

from verify import require, stream


def pair(samples):
    require(4800 <= len(samples) <= 48000 and samples.shape[1] == 2, "tone window")
    spectrum = abs(np.fft.rfft(samples, n=48000, axis=0))/len(samples)
    return np.stack([spectrum[h-2:h+3].max(axis=0) for h in (440, 660)])


def segment_check(pcm, frame_ids, fps):
    # At 1.5x and 2x the only complete second often crosses a pause.
    # Audio capture restarts there with independent initial phases. Keep
    # the original spectrum for diagnosis, and check the same ±2 Hz bands
    # and ratios on both channels of every uninterrupted 100 ms slice.
    require(fps in (30, 60) and fps <= len(frame_ids) <= 8*fps, "short dual-tone sample")
    require(abs(len(pcm)-len(frame_ids)*48000/fps) <= 1024 and
            np.isfinite(pcm).all() and np.max(abs(pcm)) < .95, "sample alignment or clipping")
    gaps = np.flatnonzero(np.diff(frame_ids) % (1 << 18) >= 150)
    require(len(gaps) == 1, "one audio phase boundary")
    split = int(gaps[0])+1
    change = split*48000//fps
    sections = []
    for begin, end in [(0, change), (change, len(pcm))]:
        # Keep 100 ms on either side clear of an AAC edge, picture rounding
        # and tempo overlap. Full-track RMS and decoder checks remain separate.
        points = range(begin+4800, end-9600+1, 4800)
        require(len(points) >= 2, "insufficient stable tone coverage")
        peaks = np.stack([pair(pcm[i:i+4800]) for i in points])
        ratios = peaks[:, 0]/np.maximum(1e-9, peaks[:, 1])
        require(np.min(peaks) > .009 and np.min(ratios) > .7 and np.max(ratios) < 1.4,
                "unbalanced uninterrupted tones")
        sections.append(dict(windows=len(points), weakest=float(np.min(peaks)),
                             min_ratio=float(np.min(ratios)), max_ratio=float(np.max(ratios))))
    whole = pair(pcm[:48000])
    return dict(split_frame=split, first_second=whole.tolist(),
                first_second_ratios=(whole[0]/np.maximum(1e-9, whole[1])).tolist(), segments=sections)


def analyze(path, ids, fps):
    pcm = []
    for block in stream(path, 8, 48000, "-map", "0:a:0", "-vn", "-f", "f32le"):
        require(len(pcm) < 9, "short tone sample budget")
        pcm.append(np.frombuffer(block, "<f4").reshape(-1, 2))
    require(pcm, "missing decoded sound")
    return segment_check(np.vstack(pcm), ids, fps)

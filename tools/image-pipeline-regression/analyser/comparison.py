"""Exact RGB16 comparison; file integrity and profile screening precede comparison."""
import numpy as np


def compare_pixels(reference, candidate):
    for a in (reference, candidate):
        if a.ndim != 3 or a.shape[-1] != 3 or not a.size or a.dtype.kind != 'u' or a.dtype.itemsize != 2:
            return {'status': 'FAIL', 'reason': 'Expected nonempty RGB16 arrays'}
    if reference.shape != candidate.shape:
        return {'status': 'FAIL', 'reason': 'Dimensions differ'}
    delta = candidate.astype(np.float64) - reference.astype(np.float64)
    changed = np.count_nonzero(np.any(delta != 0, axis=-1))
    count = reference.shape[0] * reference.shape[1]
    return dict(status='FAIL' if changed else 'PASS', pixel_count=count,
                differing_pixels=int(changed), differing_percent=100*changed/count,
                differing_channels=int(np.count_nonzero(delta)),
                max_absolute_error=float(np.abs(delta).max()),
                mae=float(np.abs(delta).mean()), rmse=float(np.sqrt(np.mean(delta**2))),
                channel_mae=np.abs(delta).mean(axis=(0,1)).tolist(),
                channel_signed_mean=delta.mean(axis=(0,1)).tolist())

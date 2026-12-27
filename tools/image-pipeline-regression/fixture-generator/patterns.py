import numpy as np

def srgb_codes(linear):
    linear = np.clip(linear, 0, 1)
    return np.rint(65535 * np.where(linear <= 0.0031308, 12.92*linear, 1.055*linear**(1/2.4)-0.055)).astype(np.uint16)

def pattern(name, shape, crop, black, white, colors, neutral, rgb_output=False):
    h, w = shape
    b = np.array(black)
    weights = np.array(neutral)[colors]
    scale = min((white - b) / weights)
    if any((x % 2 for x in shape)) or any((x % 2 for x in crop)) or min(weights) <= 0:
        raise ValueError('Expected even Bayer crop and positive neutral weights')
    top, left, ch, cw = map(int, crop)
    bottom = top + ch
    right = left + cw
    if not (0 <= top < bottom <= h and 0 <= left < right <= w):
        raise ValueError('Invalid crop')
    a = np.empty((*shape, 3) if rgb_output else shape, np.uint16)
    patches = []

    def codes(level, rgb=(1, 1, 1)):
        if rgb_output:
            return srgb_codes(level * np.array(rgb))
        return np.rint(np.clip(b + scale * weights * level * np.array(rgb)[colors], b, white)).astype(np.uint16)

    def fill(rect, v):
        y, x, Y, X = rect
        if rgb_output:
            a[y:Y, x:X] = v
        else:
            for k in range(4):
                a[y + k // 2:Y:2, x + k % 2:X:2] = v[k]

    def patch(label, rect, level, rgb=(1, 1, 1), override=None):
        v = codes(level, rgb) if override is None else np.array(override, dtype=np.uint16)
        fill(rect, v)
        y, x, Y, X = rect
        patches.append(dict(label=label, raw_rect=list(rect), crop_rect=[y - top, x - left, Y - top, X - left], linear_signal=level, relative_camera_rgb=list(rgb), **{("rgb_codes" if rgb_output else "cfa_codes"): v.tolist()}))
    fill((0, 0, h, w), codes(0.18))

    def edges(start, length, n):
        return [start + 2 * (i * (length // 2) // n) for i in range(n + 1)]

    def grid(rows, cols):
        ys = edges(top, ch, rows)
        xs = edges(left, cw, cols)
        if min(np.diff(xs)) < 2 or min(np.diff(ys)) < 2:
            raise ValueError('Crop too small')
        return [(ys[r], xs[c], ys[r + 1], xs[c + 1]) for r in range(rows) for c in range(cols)]
    info = {}
    if name == 'tonal_ramp':
        for i, rect in enumerate(grid(1, 256)):
            patch(str(i), rect, (i / 255) ** 2)
        info = {'sampling': 'quadratic; neutral maximum = first channel saturation'}
    elif name == 'tonal_zones':
        ys = edges(top, ch, 4)
        xs = edges(left, cw, 11)
        for i in range(11):
            patch('Zone ' + str(i), (top, xs[i], ys[3], xs[i + 1]), 0.9 * 2 ** (i - 10))
            patches[-1].update(ev=i - 5, nominal_reflectance=0.18 * 2 ** (i - 5))
        mid = left + 2 * (cw // 4)
        patch('sensor black', (ys[3], left, bottom, mid), 0)
        patch('sensor white', (ys[3], mid, bottom, right), None, override=[65535] * 3 if rgb_output else [white] * 4)
        info = {'exposure_mapping': 'Zone X = 90% neutral maximum; Zone V = nominal 18% reflectance, not calibrated physical reflectance'}
    elif name == 'color_patches':
        stimuli = [(1, 0.1, 0.1), (0.1, 1, 0.1), (0.1, 0.1, 1), (1, 1, 0.1), (1, 0.1, 1), (0.1, 1, 1), (1, 0.5, 0.5), (0.5, 1, 0.5), (0.5, 0.5, 1), (1, 1, 0.5), (1, 0.5, 1), (0.5, 1, 1), (1, 0.65, 0.45), (0.65, 0.35, 0.22), (0.3, 0.55, 0.8), (0.3, 0.7, 0.3), (0.8, 0.45, 0.15), (0.55, 0.3, 0.7)] + [(v, v, v) for v in (0.02, 0.05, 0.18, 0.35, 0.65, 1)]
        for i, (rect, rgb) in enumerate(zip(grid(4, 6), stimuli)):
            patch(str(i), rect, 0.75, rgb)
        info = {'color_space': 'linear sRGB stimuli encoded to sRGB' if rgb_output else 'relative white-balanced camera RGB, not calibrated display colors'}
    elif name == 'detail_patterns':
        for i, rect in enumerate(grid(2, 4)):
            y, x, Y, X = rect
            yy, xx = np.ogrid[y:Y, x:X]
            lo, hi = (0.12, 0.72) if i != 7 else (0.17, 0.19)
            if i == 0:
                mask = xx - x > (X - x) / 2 + 0.12 * (yy - y - (Y - y) / 2)
                desc = 'slanted edge'
            elif i == 1:
                mask = yy - y > (Y - y) / 2 + 0.12 * (xx - x - (X - x) / 2)
                desc = 'slanted horizontal edge'
            elif i in (2, 3, 4, 5):
                period = [2, 4, 8, 16][i - 2]
                mask = (xx - x) // (period // 2) % 2 == 0
                desc = f'vertical bars period {period} raw pixels'
            elif i == 6:
                mask = ((xx - x) // 4 + (yy - y) // 4) % 2 == 0
                desc = '4 pixel checkerboard'
            else:
                mask = ((xx - x) // 8 + (yy - y) // 8) % 2 == 0
                desc = 'low contrast checkerboard'
            mask = np.broadcast_to(mask, (Y - y, X - x))
            v0, v1 = (codes(lo), codes(hi))
            if rgb_output:
                a[y:Y, x:X] = np.where(mask[..., None], v1, v0)
            else:
                for k in range(4):
                    a[y + k // 2:Y:2, x + k % 2:X:2] = np.where(mask[k // 2::2, k % 2::2], v1[k], v0[k])
            patches.append(dict(label=desc, raw_rect=list(rect), crop_rect=[y - top, x - left, Y - top, X - left], low_codes=v0.tolist(), high_codes=v1.tolist(), low_signal=lo, high_signal=hi))
    elif name == 'noise_patches':
        rng = np.random.Generator(np.random.PCG64(20261226))
        for i, rect in enumerate(grid(3, 4)):
            level = (0.02, 0.18, 0.65)[i // 4]
            sigma = (0, 4, 16, 64)[i % 4]
            patch(str(i), rect, level)
            y, x, Y, X = rect
            v = codes(level)
            rec = patches[-1]
            if rgb_output:
                # Independent linear RGB noise, normalized to a fixed 16-bit range.
                samples = np.clip(level + rng.normal(0, sigma / 65535, (Y-y, X-x, 3)), 0, 1)
                a[y:Y, x:X] = srgb_codes(samples)
                rec['sigma_linear'] = sigma / 65535
                rec['actual_rgb_stats'] = [dict(mean=float(c.mean()), std=float(c.std()), min=int(c.min()), max=int(c.max())) for c in np.moveaxis(a[y:Y,x:X], -1, 0)]
                continue
            rec['sigma_raw_codes'] = sigma
            rec['actual_cfa_stats'] = []
            for k in range(4):
                s = a[y + k // 2:Y:2, x + k % 2:X:2]
                s[:] = np.rint(np.clip(v[k] + rng.normal(0, sigma, s.shape), b[k], white)).astype(np.uint16)
                rec['actual_cfa_stats'].append(dict(mean=float(s.mean()), std=float(s.std()), min=int(s.min()), max=int(s.max())))
        info = {'seed': 20261226, 'model': 'independent Gaussian linear RGB noise before sRGB encoding' if rgb_output else 'independent Gaussian RAW code noise, rounded and clipped', 'rng': 'PCG64', 'numpy_version': np.__version__}
    return (a, {'patches': patches, **info})

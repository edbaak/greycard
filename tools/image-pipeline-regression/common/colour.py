import hashlib, io
import numpy as np
from PIL import Image, ImageCms

def check_profile(data):
    if not data:
        raise ValueError('Missing embedded ICC profile')
    profile = ImageCms.ImageCmsProfile(io.BytesIO(data))
    if profile.profile.xcolor_space.strip() != 'RGB':
        raise ValueError('ICC profile is not RGB')
    # Numerical screening, not proof of exact ICC equivalence.
    levels = np.array([0, 16, 32, 64, 96, 128, 160, 192, 224, 255], dtype=np.uint8)
    grid = np.stack(np.meshgrid(levels, levels, levels, indexing='ij'), axis=-1).reshape(1,-1,3)
    converted = ImageCms.profileToProfile(Image.fromarray(grid), profile, ImageCms.createProfile('sRGB'), renderingIntent=1, outputMode='RGB')
    error = int(np.max(np.abs(np.asarray(converted).astype(int)-grid.astype(int))))
    if error > 2:
        raise ValueError(f'ICC profile differs from sRGB on sampled grid (max {error}/255)')
    return dict(description=ImageCms.getProfileDescription(profile).strip(), sha256=hashlib.sha256(data).hexdigest(), grid_max_error=error)


def linear_rgb(a):
    if a.dtype.kind != 'u' or a.dtype.itemsize != 2 or a.ndim != 3 or a.shape[-1] != 3:
        raise ValueError('Expected RGB uint16')
    x = a.astype(np.float64)/65535
    return np.where(x <= .04045,x/12.92,((x+.055)/1.055)**2.4)

WEIGHTS = np.array([.2126,.7152,.0722])

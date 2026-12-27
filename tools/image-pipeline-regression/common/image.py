import numpy as np
import tifffile
from .colour import check_profile, linear_rgb, WEIGHTS
from .integrity import digest

def select_primary(pages):
    """Select one primary IFD; accept only explicitly reduced auxiliary IFDs."""
    pages = list(pages)
    primary = [p for p in pages if not p.is_reduced]
    if len(primary) != 1:
        raise ValueError(f'Expected exactly one primary TIFF page; found {len(primary)}')
    p = primary[0]
    if p.subfiletype != 0 or p.is_mask:
        raise ValueError('Ambiguous primary TIFF page flags')
    for auxiliary in pages:
        if auxiliary is p:
            continue
        if (auxiliary.subfiletype != 1 or auxiliary.is_mask
                or not (0 < auxiliary.imagewidth < p.imagewidth
                        and 0 < auxiliary.imagelength < p.imagelength)):
            raise ValueError('Invalid reduced-resolution TIFF page')
    return p


def read_image(path, crop):
    with tifffile.TiffFile(path) as t:
        p = select_primary(t.pages)
        if p.photometric != 2 or p.samplesperpixel != 3 or p.bitspersample != 16:
            raise ValueError('Expected 16-bit RGB TIFF')
        if p.tags.get(274) and p.tags[274].value != 1:
            raise ValueError('Expected top-left orientation')
        a = p.asarray()
        if p.planarconfig == 2:
            a = np.moveaxis(a,0,-1)
        if a.dtype.kind != 'u' or a.dtype.itemsize != 2 or a.shape != (crop[2],crop[3],3):
            raise ValueError(f'Unexpected dtype or dimensions: {a.dtype}, {a.shape}; expected {crop[2:]} RGB uint16')
        profile = check_profile(p.tags[34675].value if 34675 in p.tags else None)
        return a, dict(width=a.shape[1],height=a.shape[0],bits=16,primary_page=int(p.index),page_count=len(t.pages),icc=profile,sha256=digest(path))


def inspect_image(path, crop):
    a, meta = read_image(path, crop)
    meta['mean_linear_luminance'] = float(linear_rgb(a).mean(axis=(0,1)) @ WEIGHTS)
    return meta

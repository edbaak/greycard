"""Independent 16-bit sRGB fixture encoding."""
import hashlib
import struct
import numpy as np
import tifffile
from PIL import ImageCms
from compact import SIZES
from patterns import pattern
from dng_backend import write_json, sha

def profile():
    data = bytearray(ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes())
    # Normalize creation date; zero profile ID means not calculated.
    data[24:36] = struct.pack('>6H', 2026, 12, 26, 0, 0, 0)
    data[84:100] = bytes(16)
    return bytes(data)

def generate_tiffs(out):
    icc = profile()
    records = []
    for name, shape in SIZES.items():
        a, details = pattern(name, shape, [0,0,*shape], [0]*4, 65535, [0,1,1,2], [1]*3, rgb_output=True)
        for patch in details['patches']:
            patch.pop('raw_rect', None)
            for key in ('low_codes','high_codes'):
                if key in patch: patch[key.replace('codes','rgb_codes')] = patch.pop(key)
            if 'relative_camera_rgb' in patch:
                patch['relative_linear_rgb'] = patch.pop('relative_camera_rgb')
            if patch['label'] in ('sensor black','sensor white'):
                patch['label'] = patch['label'].replace('sensor','RGB')
        if name == 'tonal_ramp': details['sampling'] = 'quadratic linear RGB sampling, sRGB encoded'
        if name == 'tonal_zones': details['exposure_mapping'] = 'Zone X = 90% linear RGB maximum; Zone V nominal reflectance only'
        p = out / (name+'.tif')
        tifffile.imwrite(p, a, photometric='rgb', metadata=None, iccprofile=icc, byteorder='<')
        with tifffile.TiffFile(p) as f:
            page = f.pages[0]
            actual = page.asarray()
            if actual.dtype != np.uint16 or not np.array_equal(actual,a) or page.tags[34675].value != icc or int(page.photometric)!=2:
                raise ValueError('TIFF verification failed: '+name)
        rec = dict(**details, version='0.6', fixture=name, format='tiff', shape=list(a.shape), crop=[0,0,*shape], pixel_sha256=hashlib.sha256(a.astype('<u2',copy=False).tobytes()).hexdigest(), file_sha256=sha(p), icc_sha256=hashlib.sha256(icc).hexdigest(), round_trip_exact=True)
        write_json(out/(name+'.json'),rec)
        records.append({k:rec[k] for k in ('fixture','format','shape','crop','pixel_sha256','file_sha256','round_trip_exact')})
        print(f'PASS  TIFF {name}',flush=True)
    write_json(out/'manifest.json',dict(version='0.6',format='tiff',fixtures=records))
    return records

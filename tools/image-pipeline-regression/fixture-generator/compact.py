"""Construct fresh CFA DNGs; never transplant spatial corrections."""
import os, subprocess
from pathlib import Path
import tifffile
SIZES = {'tonal_ramp': (1024, 4096), 'tonal_zones': (1024, 1536), 'color_patches': (1024, 1536), 'detail_patterns': (2048, 3072), 'noise_patches': (2048, 3072)}
KEEP = {271, 272, 50708, 50710, 50711, 50713, 50714, 50717, 50721, 50722, 50723, 50724, 50725, 50726, 50727, 50728, 50730, 50734, 50778, 50779, 50931, 50932, 50936, 50937, 50938, 50939, 50940, 50941, 50942, 50964, 50965, 50981, 50982, 50983, 33421, 33422}
PAD = 16

def convert(src, folder, runner=None):
    if src.suffix.lower() == '.dng':
        return src
    exe = Path(os.environ.get('DNG_CONVERTER', '/Applications/Adobe DNG Converter.app/Contents/MacOS/Adobe DNG Converter'))
    if not exe.is_file():
        raise ValueError('Install Adobe DNG Converter or set DNG_CONVERTER; alternatively supply a lossless mosaic DNG')
    command = [str(exe), '-c', '-d', str(folder), str(src)]
    if runner is None:
        subprocess.run(command, check=True)
    else:
        runner(command)
    files = [p for p in folder.iterdir() if p.suffix.lower() == '.dng']
    if len(files) != 1:
        raise ValueError('Expected one converted DNG')
    return files[0]

def write_seed(src, dest, a, pad=0):
    h, w = a.shape
    with tifffile.TiffFile(src) as f:
        root = f.pages[0]
        raw = next((p for p in [root, *(root.pages or [])] if int(p.photometric) == 32803))
        tags = {t.code: t for p in (root, raw) for t in p.tags.values() if t.code in KEEP}
        if 50721 not in tags or 50708 not in tags:
            raise ValueError('Missing camera calibration')
        if 50711 in tags and tags[50711].value != 1:
            raise ValueError('Only rectangular CFA supported')
        if 50941 in tags and tags[50941].value != 0:
            raise ValueError('Profile embedding policy not unrestricted; use a suitable template')
        extra = [(t.code, int(t.dtype), t.count, t.value, False) for t in tags.values()]
    extra += [(50706, 1, 4, (1, 4, 0, 0), False), (50707, 1, 4, (1, 3, 0, 0), False), (274, 3, 1, 1, False), (50829, 4, 4, (0, 0, h, w), False), (50719, 4, 2, (pad, pad), False), (50720, 4, 2, (w - 2 * pad, h - 2 * pad), False), (50718, 5, 2, (1, 1, 1, 1), False)]
    tifffile.imwrite(dest, a, photometric=32803, subfiletype=0, metadata=None, compression=None, byteorder='<', extratags=extra)

#!/usr/bin/env python3
"""Generate the five standard RAW regression fixtures."""
import argparse, hashlib, json, os, tempfile, subprocess, sys
from pathlib import Path
import numpy as np
import tifffile
from dng_fixture import calibration, digest
from compact import SIZES, PAD, KEEP, convert, write_seed

NAMES=('tonal_ramp','tonal_zones','color_patches','detail_patterns','noise_patches')
def sha(p):
    h=hashlib.sha256()
    with p.open('rb') as f:
        for chunk in iter(lambda: f.read(1024*1024), b''): h.update(chunk)
    return h.hexdigest()
def metadata(p):
    def walk(pages):
        for page in pages:
            yield page
            if page.pages: yield from walk(page.pages)
    def val(v):
        if isinstance(v,bytes): return {'bytes':len(v),'sha256':hashlib.sha256(v).hexdigest()}
        if isinstance(v,np.ndarray): return v.tolist()
        if isinstance(v,(tuple,list)): return [val(x) for x in v]
        if isinstance(v,(int,float,str)) or v is None: return v
        return str(v)
    with tifffile.TiffFile(p) as f:
        raw=next(x for x in walk(f.pages) if int(x.photometric)==32803)
        tags={}
        for page in (f.pages[0],raw):
            for t in page.tags.values():
                if t.code in KEEP | {254, 274, 50706, 50707, 50718, 50719, 50720, 50829}:
                    value = val(t.value)
                    if isinstance(value, list) and len(value) > 64:
                        value = {'count': len(value), 'sha256': hashlib.sha256(json.dumps(value, separators=(',', ':')).encode()).hexdigest()}
                    tags[str(t.code)] = {'name': t.name, 'type': int(t.dtype), 'value': value}
        def nums(code,default):
            t=raw.tags.get(code)
            if t is None:return default
            v=list(t.value)
            return [v[i]/v[i+1] for i in range(0,len(v),2)] if int(t.dtype) in (5,10) else v
        h,w=raw.shape; active=nums(50829,[0,0,h,w]); origin=nums(50719,[0,0]); size=nums(50720,[w,h]); crop=[active[0]+origin[1],active[1]+origin[0],size[1],size[0]]
        return (h,w),crop,tags

from patterns import pattern

def padded_pattern(name, cal):
    shape = SIZES[name]
    interior, details = pattern(name, shape, [0, 0, *shape], *cal)
    a = np.empty(tuple(v + 2 * PAD for v in shape), dtype=np.uint16)
    for r in range(2):
        for c in range(2):
            a[r::2, c::2] = np.pad(interior[r::2, c::2], PAD // 2, mode='edge')
    for patch in details['patches']:
        patch['raw_rect'] = [v + PAD for v in patch['raw_rect']]
    return a, details, digest(interior)


def write_json(path, record):
    path.write_text(json.dumps(record, indent=2, allow_nan=False) + '\n')


def publish(staging, out, names):
    published = []
    try:
        for name in names:
            os.link(staging / name, out / name)
            published.append(out / name)
    except OSError:
        for path in published:
            path.unlink()
        raise


def logged_run(command, log):
    env = os.environ.copy()
    env.pop('DNG_REPLACE_RAW', None)
    result = subprocess.run(list(map(str, command)), env=env,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            text=True, errors='replace')
    log.write(result.stdout + '\n')
    log.flush()
    for line in result.stdout.splitlines():
        if 'warning' in line.lower() or 'error' in line.lower():
            print(line, file=sys.stderr)
    result.check_returncode()
    if '*** Error:' in result.stdout:
        raise ValueError('SDK reported an error; see validation log')


def generate(src, source, out, backend, names, log):
    template_shape, template_crop, tags = metadata(src)
    cal = calibration(src)
    black, white, colors, neutral = cal
    if (neutral is None or len(neutral) != 3 or
        not all(np.isfinite(v) and v > 0 for v in neutral) or
        not all(np.isfinite(v) and v == round(v) and 0 <= v < white for v in black) or
        not np.isfinite(white) or white != round(white) or white > 65535):
        raise ValueError('Requires positive RGB neutral and valid integer sensor levels')
    common = dict(version='0.5', source_sha256=sha(source), template_sha256=sha(src),
                  backend_sha256=sha(backend), template_shape=template_shape,
                  template_crop=template_crop, black=black, white=white,
                  cfa_colors=colors, as_shot_neutral=neutral, template_tags=tags,
                  coordinates='half-open [top,left,bottom,right]; crop is [top,left,height,width]',
                  numpy_version=np.__version__, padding=PAD)
    print('Camera:', tags.get('272', {}).get('value', 'Unknown'))
    with tempfile.TemporaryDirectory(dir=out) as td:
        t = Path(td)
        records = []
        for name in NAMES:
            a, details, interior_hash = padded_pattern(name, cal)
            shape = a.shape
            crop = [PAD, PAD, *SIZES[name]]
            seed = t / 'seed.dng'
            candidate = t / (name + '.dng')
            write_seed(src, seed, a, PAD)
            logged_run([backend, '-dng', candidate, seed], log)
            verified = t / 'verified.tif'
            verified.unlink(missing_ok=True)
            logged_run([backend, '-1', verified, candidate], log)
            actual = tifffile.imread(verified)
            if actual.dtype != np.uint16 or not np.array_equal(a, actual):
                raise ValueError(f'Round-trip mismatch: {name}')
            output_shape, output_crop, output_tags = metadata(candidate)
            if output_shape != shape or output_crop != crop or calibration(candidate) != cal:
                raise ValueError(f'Output calibration or geometry changed: {name}')
            rec = {**details, 'version': '0.5', 'shape': shape, 'crop': crop,
                   'fixture': name, 'raw_sha256': digest(a),
                   'interior_raw_sha256': interior_hash, 'dng_sha256': sha(candidate),
                   'output_tags': output_tags, 'round_trip_exact': True}
            write_json(t / (name + '.json'), rec)
            records.append({k: rec[k] for k in ('fixture', 'raw_sha256', 'interior_raw_sha256', 'dng_sha256', 'round_trip_exact')})
            h, w = SIZES[name]
            print(f'PASS  {name:16s} {w} x {h}', flush=True)
        write_json(t / 'manifest.json', {**common, 'fixtures': records})
        publish(t, out, names)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('template', type=Path)
    p.add_argument('output', type=Path)
    args = p.parse_args()
    source = args.template.expanduser().resolve()
    out = args.output.expanduser().resolve()
    backend = Path(os.environ.get('DNG_FIXTURE_BACKEND', 'dng_validate')).expanduser().resolve()
    if not source.is_file() or not backend.is_file():
        p.error('Input or SDK backend missing')
    names = [n + ext for n in NAMES for ext in ('.dng', '.json')] + ['manifest.json']
    try:
        out.mkdir(parents=True, exist_ok=True)
        if any((out / n).exists() for n in names + ['validation.log']):
            raise ValueError('Output files already exist; choose a new directory')
        print('Generating RAW regression fixtures...')
        with (out / 'validation.log').open('x') as log, tempfile.TemporaryDirectory() as conversion:
            if source.suffix.lower() != '.dng':
                print('Converting native RAW to DNG...')
            src = convert(source, Path(conversion), lambda cmd: logged_run(cmd, log))
            generate(src, source, out, backend, names, log)
        print(f'\nSUCCESS: 5/5 verified; output: {out}')
        return 0
    except (OSError, ValueError, KeyError, StopIteration, subprocess.SubprocessError) as exc:
        print(f'ERROR: {exc}\nDiagnostics: {out / "validation.log"}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())

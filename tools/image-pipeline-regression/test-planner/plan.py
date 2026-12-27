#!/usr/bin/env python3
"""Freeze an application-independent sample plan and check sample completeness."""
import argparse
import csv
import hashlib
import json
from decimal import Decimal, ROUND_HALF_UP
from pathlib import Path
import sys
import tempfile


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def load(path):
    return json.loads(path.read_text())


def number(x):
    d = Decimal(str(x))
    if not d.is_finite():
        raise ValueError('Non-finite slider value')
    return d


def text(d):
    return format(d.normalize(), 'f') if d else '0'


def samples(scale, increment):
    lo, hi, anchor = (number(scale[k]) for k in ('min', 'max', 'default'))
    step = number(scale['step']) if scale.get('step') is not None else None
    if not lo <= anchor <= hi or lo == hi or (step is not None and step <= 0):
        raise ValueError('Invalid slider range or step')
    if type(increment) is not int or not 0 < increment <= 100:
        raise ValueError('Increment must be an integer from 1 to 100')
    if step is not None and any((v-lo) % step for v in (hi, anchor)):
        raise ValueError('Default and maximum must lie on the minimum-anchored step grid')
    points = sorted({0, -100, 100} | {sign*p for p in range(increment, 100, increment) for sign in (-1, 1)})
    unique = {}
    for p in points:
        if (p < 0 and lo == anchor) or (p > 0 and hi == anchor):
            continue
        target = anchor + Decimal(p)/100 * (anchor-lo if p < 0 else hi-anchor)
        actual = target if step is None else lo + ((target-lo)/step).to_integral_value(rounding=ROUND_HALF_UP)*step
        candidate = (p, target, actual)
        # Prefer the default and boundaries, then the closest requested point.
        rank = lambda c: (c[0] not in (0,-100,100), abs(c[1]-c[2]), abs(c[0]))
        if actual not in unique or rank(candidate) < rank(unique[actual]):
            unique[actual] = candidate
    return [dict(percent=p, requested=text(t), value=text(a)) for p,t,a in sorted(unique.values(), key=lambda c:c[2])]


def token(p):
    return ('m' if p < 0 else 'p' if p > 0 else 'z') + f'{abs(p):03d}'


def build(config, root, profile):
    master = root/'manifest.json'
    manifest = load(master)
    if manifest['version'] != '0.6':
        raise ValueError('Expected fixture manifest v0.6')
    entries = {e['id']: e for e in manifest['fixtures']}
    if len(entries) != len(manifest['fixtures']):
        raise ValueError('Duplicate fixture IDs')
    control = config['control']
    if not control.isidentifier():
        raise ValueError('Invalid control ID')
    cases, inputs = [], {}
    for mode in ('automated',):
        scale = config[mode]
        for fid in config[mode+'_fixtures']:
            e = entries[fid]
            fmt, name = fid.split('/')
            if fmt not in ('dng','tiff') or not name.isidentifier() or e['format'] != fmt:
                raise ValueError('Invalid fixture ID')
            if fid not in inputs:
                paths = [root/e[k] for k in ('image','manifest')]
                if any(not p.resolve().is_relative_to(root.resolve()) for p in paths):
                    raise ValueError('Fixture path outside collection')
                rec = load(paths[1])
                pixel_key = 'raw_sha256' if fmt == 'dng' else 'pixel_sha256'
                if not e['round_trip_exact'] or rec[pixel_key] != e['pixel_sha256'] or rec['crop'] != e['crop']:
                    raise ValueError('Inconsistent fixture manifest: '+fid)
                file_hash = digest(paths[0])
                if rec.get('file_sha256') and rec['file_sha256'] != file_hash:
                    raise ValueError('Fixture file checksum mismatch: '+fid)
                inputs[fid] = dict(image=e['image'], manifest=e['manifest'], file_sha256=file_hash, manifest_sha256=digest(paths[1]), pixel_sha256=e['pixel_sha256'], crop=e['crop'])
            for s in samples(scale, config['profiles'][profile]):
                filename = f'{fmt}__{name}__{control}__{token(s["percent"])}pct.tif'
                cases.append(dict(id=mode+'/'+filename[:-4], mode=mode, fixture=fid, control=control, **s, unit=scale.get('unit'), output=mode+'/'+filename))
    if len({c['id'] for c in cases}) != len(cases):
        raise ValueError('Duplicate cases')
    return dict(schema_version='0.7', profile=profile, fixture_manifest_sha256=digest(master), definition=config, inputs=inputs, cases=cases)


def publish(plan, out):
    if out.exists():
        raise ValueError('Output already exists: '+str(out))
    out.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        stage=Path(temp)/'plan'; stage.mkdir()
        (stage/'test-plan.json').write_text(json.dumps(plan,indent=2)+'\n')
        (stage/'test-plan.md').write_text('# Automated test plan\n\n'+str(len(plan['cases']))+' cases\n')
        stage.rename(out)


def verify(plan, mode, directory):
    if not directory.is_dir():
        raise ValueError('Sample directory missing: '+str(directory))
    expected={Path(c['output']).name for c in plan['cases'] if c['mode']==mode}
    if not expected:
        raise ValueError('No cases for selected mode')
    actual={p.name for p in directory.iterdir() if p.is_file() and p.suffix.lower() in ('.tif','.tiff')}
    empty={n for n in expected & actual if (directory/n).stat().st_size==0}
    return dict(expected=len(expected), present=len(expected & actual), missing=sorted(expected-actual), unexpected=sorted(actual-expected), empty=sorted(empty))


def main():
    p=argparse.ArgumentParser(description=__doc__); sub=p.add_subparsers(dest='command',required=True)
    g=sub.add_parser('generate'); g.add_argument('fixtures',type=Path); g.add_argument('output',type=Path); g.add_argument('--definition',type=Path,default=Path(__file__).with_name('exposure.json')); g.add_argument('--profile',choices=['regression','exhaustive'],default='regression')
    v=sub.add_parser('verify'); v.add_argument('plan',type=Path); v.add_argument('mode',choices=['automated']); v.add_argument('samples',type=Path)
    a=p.parse_args()
    try:
        if a.command=='generate':
            plan=build(load(a.definition),a.fixtures,a.profile); publish(plan,a.output)
            for mode in ('automated',): print(f'{mode}: {sum(c["mode"]==mode for c in plan["cases"])} cases')
            print('Plan:',a.output); return 0
        result=verify(load(a.plan),a.mode,a.samples); print(json.dumps(result,indent=2)); return int(any(result[k] for k in ('missing','unexpected','empty')))
    except (OSError,ValueError,KeyError,TypeError,ArithmeticError) as e:
        print('ERROR:',e,file=sys.stderr); return 2


if __name__=='__main__':
    sys.exit(main())

#!/usr/bin/env python3
"""Verify two completed runs against their frozen plan and baseline."""
import argparse, sys
from pathlib import Path
from decimal import Decimal
import numpy as np
import tifffile
from run import load, digest, make_recipe, inspect_image
from common.image import select_primary


def pixels(path):
    with tifffile.TiffFile(path) as t:
        p=select_primary(t.pages)
        a=p.asarray()
        return np.moveaxis(a,0,-1) if p.planarconfig==2 else a


def verify(a,b):
    reports=[load(r/'execution.json') for r in (a,b)]
    for key in ('binary_sha256','plan_sha256','backend','platform','version','settings','smoke','baseline_provisional'):
        if reports[0][key]!=reports[1][key]: raise ValueError('Run mismatch: '+key)
    base=load(a/'baseline.gcp'); plan=load(a/'test-plan.json')
    cases=[c for c in plan['cases'] if c['mode']=='automated']
    if reports[0]['smoke']:
        cases=[c for c in cases if c['fixture'] in ('dng/tonal_ramp','tiff/tonal_ramp') and Decimal(c['value']) in (-1,0,1)]
    expected={Path(c['output']).stem:c for c in cases}
    if not expected or len(expected)!=len(cases): raise ValueError('Invalid expected cases')
    for r,report in zip((a,b),reports):
        if report['status']!='exported' or load(r/'baseline.gcp')!=base or digest(r/'test-plan.json')!=report['plan_sha256']: raise ValueError('Incomplete or modified run')
        if 'baseline_sha256' in report and digest(r/'baseline.gcp')!=report['baseline_sha256']: raise ValueError('Modified baseline')
        entries={Path(c['id']).name:c for c in report['cases']}
        if set(entries)!=set(expected) or len(entries)!=len(report['cases']): raise ValueError('Report case mismatch')
        for folder,suffix in [('recipes','.gcp'),('automated','.tif')]:
            if {p.name for p in (r/folder).iterdir()}!={n+suffix for n in expected}: raise ValueError('Unexpected collection: '+folder)
        for n,c in expected.items():
            e=entries[n]; path=r/'automated'/(n+'.tif')
            if e['status']!='passed' or e['value']!=c['value'] or e['fixture']!=c['fixture'] or digest(path)!=e['sha256']: raise ValueError('Invalid recorded export: '+n)
            inspect_image(path,plan['inputs'][c['fixture']]['crop'])
    passed=0
    for n,c in expected.items():
        recipe=all(load(r/'recipes'/(n+'.gcp'))==make_recipe(base,n,c['value']) for r in (a,b))
        x,y=(pixels(r/'automated'/(n+'.tif')) for r in (a,b))
        equal=x.dtype.kind==y.dtype.kind and x.dtype.itemsize==y.dtype.itemsize and np.array_equal(x,y)
        print(f'{n}: recipe={"PASS" if recipe else "FAIL"}, pixels={"PASS" if equal else "FAIL"}')
        passed+=recipe and equal
    print(f'{passed}/{len(expected)} cases passed')
    return passed==len(expected)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__); p.add_argument('first',type=Path); p.add_argument('second',type=Path); a=p.parse_args()
    try: sys.exit(0 if verify(a.first,a.second) else 1)
    except Exception as e: print('ERROR:',e,file=sys.stderr); sys.exit(2)

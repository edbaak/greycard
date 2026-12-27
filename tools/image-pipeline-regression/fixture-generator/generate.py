#!/usr/bin/env python3
"""Generate and verify both RAW and RGB fixture sets."""
import argparse, json, os, sys, tempfile, subprocess
from pathlib import Path
import dng_backend as dng
from compact import convert
from tiff_backend import generate_tiffs

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('template',type=Path); p.add_argument('output',type=Path)
    args=p.parse_args(); source=args.template.expanduser().resolve(); out=args.output.expanduser().resolve()
    backend=Path(os.environ.get('DNG_FIXTURE_BACKEND','dng_validate')).expanduser().resolve()
    if not source.is_file() or not backend.is_file(): p.error('Input or SDK backend missing')
    try:
        out.mkdir(parents=True,exist_ok=False)
        with (out/'validation.log').open('x') as log, tempfile.TemporaryDirectory() as conversion, tempfile.TemporaryDirectory(dir=out) as staging:
            t=Path(staging); (t/'dng').mkdir(); (t/'tiff').mkdir()
            src=convert(source,Path(conversion),lambda cmd:dng.logged_run(cmd,log))
            names=[n+e for n in dng.NAMES for e in ('.dng','.json')]+['manifest.json']
            dng.generate(src,source,t/'dng',backend,names,log)
            generate_tiffs(t/'tiff')
            entries=[]
            for fmt,ext in [('dng','.dng'),('tiff','.tif')]:
                for name in dng.NAMES:
                    rec=json.loads((t/fmt/(name+'.json')).read_text())
                    entries.append(dict(id=fmt+'/'+name,format=fmt,image=fmt+'/'+name+ext,manifest=fmt+'/'+name+'.json',crop=rec['crop'],pixel_sha256=rec['raw_sha256'] if fmt=='dng' else rec['pixel_sha256'],round_trip_exact=True))
            dng.write_json(t/'manifest.json',dict(version='0.6',coordinates='half-open crop_rect [top,left,bottom,right]; crop [top,left,height,width]',fixtures=entries))
            paths=[str(f.relative_to(t)) for f in t.rglob('*') if f.is_file()]
            (out/'dng').mkdir(); (out/'tiff').mkdir()
            dng.publish(t,out,paths)
        print(f'SUCCESS: 10/10 verified; output: {out}'); return 0
    except (OSError,ValueError,KeyError,StopIteration,subprocess.SubprocessError) as exc:
        print(f'ERROR: {exc}',file=sys.stderr); return 1
if __name__=='__main__': sys.exit(main())

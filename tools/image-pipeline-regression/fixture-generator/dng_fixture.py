#!/usr/bin/env python3
"""Independent fixture CLI using the verified Adobe SDK backend."""
import argparse, os, subprocess, tempfile, json, hashlib, sys
from pathlib import Path
import numpy as np
import tifffile

def digest(a): return hashlib.sha256(a.astype('<u2',copy=False).tobytes()).hexdigest()
def run(backend, args, raw=None):
    env=os.environ.copy(); env.pop('DNG_REPLACE_RAW',None)
    if raw is not None: env['DNG_REPLACE_RAW']=str(raw)
    subprocess.run([str(backend),*map(str,args)],env=env,check=True)
def extract(backend, src, folder, name):
    p=folder/name; run(backend,['-1',p,src]); a=tifffile.imread(p)
    if a.ndim!=2 or a.dtype!=np.uint16: raise ValueError('Expected single-plane uint16 RAW')
    return a

def stats(a):
    return {'shape':list(a.shape),'sha256':digest(a),'cfa':[{'position':[r,c],'mean':float(s.mean()),'stddev':float(s.std()),'min':int(s.min()),'max':int(s.max())} for r in range(2) for c in range(2) for s in [a[r::2,c::2]]]}
def calibration(src):
    """Read supported Bayer calibration without decoding compressed pixels."""
    def walk(pages):
        for page in pages:
            yield page
            if page.pages: yield from walk(page.pages)
    def numbers(tag):
        v=tag.value
        v=list(v) if isinstance(v,(tuple,list,bytes)) else [v]
        if int(tag.dtype) in (5,10):
            v=[v[i]/v[i+1] for i in range(0,len(v),2)]
        return v
    with tifffile.TiffFile(src) as f:
        pages=list(walk(f.pages))
        raws=[p for p in pages if int(p.photometric)==32803]
        if len(raws)!=1: raise ValueError('Expected exactly one CFA RAW IFD')
        r=raws[0]; t=r.tags; root=f.pages[0].tags
        if tuple(t[33421].value)!=(2,2) or list(t[33422].value).count(1)!=2:
            raise ValueError('Only 2x2 RGB Bayer CFA is supported')
        colors=list(t[33422].value)
        if sorted(colors)!=[0,1,1,2] or (50710 in t and list(t[50710].value)!=[0,1,2]):
            raise ValueError('Unsupported CFA plane colors')
        if any(k in t for k in (50712,50715,50716)):
            raise ValueError('Linearization tables and spatial black corrections are unsupported')
        if 50829 in t and any(int(x)%2 for x in t[50829].value[:2]):
            raise ValueError('Odd active-area origin is unsupported')
        black=numbers(t[50714]) if 50714 in t else [0]
        if len(black)==1: black*=4
        elif len(black)!=4 or 50713 not in t or tuple(t[50713].value)!=(2,2):
            raise ValueError('Unsupported black level layout')
        white=numbers(t[50717]) if 50717 in t else [(1<<r.bitspersample)-1]
        if len(white)!=1: raise ValueError('Expected one sensor white level')
        neutral=t.get(50728) or root.get(50728)
        n=numbers(neutral) if neutral is not None else None
        return black,white[0],colors,n

def gradient_pattern(shape, black, white, weights):
    b=np.asarray(black,dtype=float); w=np.asarray(weights,dtype=float)
    if b.shape!=(4,) or w.shape!=(4,) or not np.all(np.isfinite(b)) or not np.all(np.isfinite(w)) or not np.isfinite(white) or np.any(b<0) or np.any(b>=white) or white>65535 or np.any(w<=0):
        raise ValueError('Invalid gradient calibration or nonpositive reference signal')
    if shape[0]%2 or shape[1]%2 or shape[1]<4: raise ValueError('Expected even Bayer dimensions and at least two CFA columns')
    scale=np.min((white-b)/w)
    ramp=np.linspace(0,1,shape[1]//2)
    result=np.empty(shape,dtype=np.uint16)
    for i in range(4):
        result[i//2::2,i%2::2]=np.rint(np.clip(b[i]+w[i]*scale*ramp,b[i],white)).astype(np.uint16)
    return result

def main():
    p=argparse.ArgumentParser(description=__doc__); p.add_argument('--backend',type=Path,default=Path(os.environ.get('DNG_FIXTURE_BACKEND','dng_validate'))); sub=p.add_subparsers(dest='cmd',required=True)
    for name in ['inspect','extract','uncompress','replace','flatten','compare','zones','gradient']:
        q=sub.add_parser(name); q.add_argument('template',type=Path)
        if name=='compare': q.add_argument('other',type=Path)
        elif name!='inspect': q.add_argument('output',type=Path)
        if name=='replace': q.add_argument('--raw',type=Path,required=True)
        if name in ('flatten','zones','gradient'): q.add_argument('--values',nargs=4,type=int); q.add_argument('--black',nargs=4,type=int,default=None); q.add_argument('--white',type=int,default=None)
        if name=='gradient': q.add_argument('--mode',choices=['neutral','reference','sensor'],default='neutral')
    a=p.parse_args(); backend=a.backend.expanduser().resolve(); src=a.template.expanduser().resolve()
    if not backend.is_file(): raise ValueError(f'Backend missing: {backend}')
    with tempfile.TemporaryDirectory() as tmp:
        t=Path(tmp); original=extract(backend,src,t,'original.tif')
        if a.cmd=='inspect': print(json.dumps(stats(original),indent=2)); return
        if a.cmd=='compare':
            b=extract(backend,a.other.resolve(),t,'other.tif'); same=original.shape==b.shape and np.array_equal(original,b); print(json.dumps({'equal':same,'first':stats(original),'second':stats(b)},indent=2)); return 0 if same else 1
        out=a.output.expanduser().resolve()
        def publish(dest, expected, replace=True):
            if dest.exists() or dest==src: raise ValueError(f'Refusing overwrite: {dest}')
            dest.parent.mkdir(parents=True,exist_ok=True)
            raw=t/'replacement.raw'; expected.astype('<u2').tofile(raw)
            with tempfile.TemporaryDirectory(dir=dest.parent) as staging:
                candidate=Path(staging)/'candidate.dng'; run(backend,['-dng',candidate,src],raw if replace else None)
                actual=extract(backend,candidate,t,'verified.tif')
                if not np.array_equal(expected,actual): raise ValueError('RAW round-trip mismatch')
                # Atomic no-overwrite publication on same filesystem.
                os.link(candidate,dest)
            print(f'PASS: {dest} ({expected.size:,} samples)')
            return {'file':str(dest),'template':str(src),'sensor':stats(expected)}
        if a.cmd=='extract':
            with out.open('xb') as f: original.astype('<u2').tofile(f)
            return
        if a.cmd=='uncompress': publish(out,original,False); return
        if a.cmd=='replace':
            if a.raw.stat().st_size!=original.size*2: raise ValueError('Incorrect raw byte count')
            publish(out,np.fromfile(a.raw,dtype='<u2').reshape(original.shape)); return
        h,w=original.shape; roi=original[(h//4)&~1:(3*h//4)&~1,(w//4)&~1:(3*w//4)&~1]
        vals=a.values or [round(float(roi[r::2,c::2].mean())) for r in range(2) for c in range(2)]
        black,white,colors,neutral=calibration(src)
        a.black=a.black if a.black is not None else black
        a.white=a.white if a.white is not None else white
        if a.cmd=='gradient':
            if a.mode=='neutral':
                if a.values is not None: raise ValueError('--values requires --mode reference')
                if neutral is None or len(neutral)!=3: raise ValueError('Missing RGB AsShotNeutral')
                weights=[neutral[c] for c in colors]
            elif a.mode=='reference': weights=[v-b for v,b in zip(vals,a.black)]
            else:
                if a.values is not None: raise ValueError('--values requires --mode reference')
                weights=[1]*4
            print(json.dumps({'mode':a.mode,'black':a.black,'white':a.white,'cfa_colors':colors,'weights':weights},indent=2))
            publish(out,gradient_pattern(original.shape,a.black,a.white,weights)); return
        if any(not 0<=b<=v<=a.white<=65535 for b,v in zip(a.black,vals)): raise ValueError('Invalid black/reference/white levels')
        def pattern(ev):
            result=np.empty_like(original)
            for i,(v,b) in enumerate(zip(vals,a.black)):
                result[i//2::2,i%2::2]=np.rint(np.clip(b+(v-b)*ev,b,a.white)).astype(np.uint16)
            return result
        if a.cmd=='flatten': publish(out,pattern(1)); return
        out.mkdir(parents=True,exist_ok=True); manifest=out/'manifest.json'
        if manifest.exists() or any((out/f'zone_{i:02d}.dng').exists() for i in range(11)): raise ValueError('Zone output already exists')
        records=[]
        for i in range(11): records.append({'zone':i,'relative_ev':i-5,**publish(out/f'zone_{i:02d}.dng',pattern(2.0**(i-5)))})
        with manifest.open('x') as f: json.dump({'black':a.black,'white':a.white,'reference':vals,'fixtures':records},f,indent=2)
if __name__=='__main__':
    try: sys.exit(main() or 0)
    except (ValueError,OSError,subprocess.CalledProcessError) as e: print(f'ERROR: {e}',file=sys.stderr); sys.exit(2)

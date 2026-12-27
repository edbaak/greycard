#!/usr/bin/env python3
"""Execute frozen exposure cases with an isolated Greycard CLI."""
import argparse, copy, hashlib, json, os, platform, shutil, subprocess, sys
from pathlib import Path
from datetime import datetime, timezone
from decimal import Decimal
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from common.image import inspect_image
from common.integrity import digest

SETTINGS=dict(export_format='TIFF 16-bit',export_space='sRGB',export_embed=True,export_size='Full',export_sharpen='Off',export_metadata='None',export_mark='Off',export_border=False,lens_on_new=False)
EXPORT=dict(format='TIFF',bits=16,color_space='sRGB',resize=False,output_sharpening=False)
def load(p): return json.loads(p.read_text())
def write(p,x):
    tmp=p.with_suffix(p.suffix+'.tmp'); tmp.write_text(json.dumps(x,indent=2)+'\n'); tmp.replace(p)
def now(): return datetime.now(timezone.utc).isoformat()
def inside(root,name):
    p=(root/name).resolve()
    if not p.is_relative_to(root.resolve()): raise ValueError('Path outside fixture collection')
    return p

def prepare(plan,root,smoke):
    if plan['schema_version']!='0.7' or plan['definition']['control']!='exposure' or plan['definition']['export']!=EXPORT: raise ValueError('Unsupported plan')
    if digest(root/'manifest.json')!=plan['fixture_manifest_sha256']: raise ValueError('Master manifest changed')
    cases=[c for c in plan['cases'] if c['mode']=='automated']
    if not cases: raise ValueError('No automated cases')
    names=set(); sources={}; identities=set()
    for c in cases:
        v=Decimal(c['value']); name=Path(c['output']).name
        if c['control']!='exposure' or c['unit']!='EV' or not v.is_finite() or not -5<=v<=5 or c['output']!='automated/'+name or not name.endswith('.tif') or name in names: raise ValueError('Invalid or duplicate case')
        fid=c['fixture']; inp=plan['inputs'][fid]
        identity=(fid,v)
        if identity in identities or c['id'] != 'automated/'+name[:-4] or not Path(name).stem.replace('_','').isalnum(): raise ValueError('Invalid case identity')
        identities.add(identity); names.add(name)
        if fid not in sources:
            for k,h in [('image','file_sha256'),('manifest','manifest_sha256')]:
                if digest(inside(root,inp[k]))!=inp[h]: raise ValueError('Fixture changed: '+inp[k])
            sources[fid]=inside(root,inp['image'])
    if smoke:
        cases=[c for c in cases if c['fixture'] in ('dng/tonal_ramp','tiff/tonal_ramp') and Decimal(c['value']) in (-1,0,1)]
        if {(c['fixture'],Decimal(c['value'])) for c in cases} != {(f,v) for f in ('dng/tonal_ramp','tiff/tonal_ramp') for v in (-1,0,1)}: raise ValueError('Expected six smoke cases')
    return cases,sources

def make_recipe(base,name,value):
    preset=copy.deepcopy(base)
    preset['name']=name
    preset['edit']['light']['exposure']=float(Decimal(value))
    return preset

def execute(planpath,root,out,binary,baseline=None,smoke=True,case_id=None):
    planpath=planpath.resolve(); root=root.resolve(); out=out.resolve(); plan=load(planpath)
    cases,sources=prepare(plan,root,smoke)
    if case_id is not None:
        cases=[c for c in cases if c['id']==case_id]
        if len(cases)!=1: raise ValueError('Unknown case ID: '+case_id)
    if baseline is None and not smoke: raise ValueError('Full run requires an explicitly reviewed baseline preset')
    base=load(baseline) if baseline else dict(version=10,name='Provisional exposure smoke',sections=['light'],edit={'light':{}})
    if 'light' not in base['sections'] or not isinstance(base['edit']['light'],dict): raise ValueError('Baseline must include light section')
    binary=Path(shutil.which(str(binary)) or binary).resolve()
    if not binary.is_file() or not os.access(binary,os.X_OK): raise ValueError('CLI executable not found')
    if out.is_relative_to(root) or root.is_relative_to(out): raise ValueError('Output overlaps fixture collection')
    out.mkdir(parents=True,exist_ok=False)
    for d in ('automated','recipes','logs','inputs','environment/config/greycard','environment/data','environment/cache','environment/home'): (out/d).mkdir(parents=True)
    env=os.environ.copy()
    for k,d in [('XDG_CONFIG_HOME','config'),('XDG_DATA_HOME','data'),('XDG_CACHE_HOME','cache'),('HOME','home')]: env[k]=str(out/'environment'/d)
    write(out/'environment/config/greycard/settings.json',SETTINGS)
    shutil.copyfile(planpath,out/'test-plan.json'); write(out/'baseline.gcp',base)
    rec=dict(status='running',started=now(),smoke=smoke,baseline_provisional=baseline is None,backend='cpu',binary=str(binary),binary_sha256=digest(binary),platform=platform.platform(),plan_sha256=digest(out/'test-plan.json'),baseline_sha256=digest(out/'baseline.gcp'),preset_version=base['version'],processing_version=base['edit'].get('process'),settings=SETTINGS,cases=[])
    report=out/'execution.json'; write(report,rec)
    try:
        ver=subprocess.run([str(binary),'--version'],env=env,capture_output=True,text=True,check=True,timeout=30); rec['version']=(ver.stdout+ver.stderr).strip()
        for c in cases:
            name=Path(c['output']).name; inp=plan['inputs'][c['fixture']]; target=out/'automated'/name
            # Fresh isolated source per case, no inherited sidecars.
            folder=out/'inputs'/target.stem; folder.mkdir(); source=folder/sources[c['fixture']].name
            shutil.copyfile(sources[c['fixture']],source)
            if digest(source)!=inp['file_sha256']: raise ValueError('Copied input differs')
            preset=make_recipe(base,target.stem,c['value'])
            recipe=out/'recipes'/(target.stem+'.gcp'); write(recipe,preset)
            argv=[str(binary),'export',str(source),str(target),'--preset',str(recipe),'--no-sidecars','--cpu','--on-exists','overwrite']
            entry=dict(id=c['id'],value=c['value'],fixture=c['fixture'],command=argv,status='running'); rec['cases'].append(entry); write(report,rec)
            with (out/'logs'/(target.stem+'.txt')).open('w') as log:
                proc=subprocess.run(argv,env=env,stdout=log,stderr=subprocess.STDOUT,timeout=180)
            if proc.returncode: raise ValueError(f'Export failed ({proc.returncode}): {name}')
            entry.update(inspect_image(target,inp['crop'])); entry['status']='passed'; write(report,rec); shutil.rmtree(folder)
            print('EXPORTED',name,flush=True)
        if digest(binary)!=rec['binary_sha256']: raise ValueError('Executable changed during run')
        rec['status']='exported'
    except BaseException as e:
        rec['status']='failed'; rec['error']=str(e)
        if rec['cases'] and rec['cases'][-1]['status']=='running':
            rec['cases'][-1].update(status='failed',error=str(e))
        raise
    finally:
        rec['finished']=now(); write(report,rec)
    print(f'{len(cases)} validated exports; not approved regression baselines')

def main():
    p=argparse.ArgumentParser(description=__doc__); p.add_argument('plan',type=Path); p.add_argument('fixtures',type=Path); p.add_argument('output',type=Path); p.add_argument('--greycard',required=True); p.add_argument('--baseline',type=Path); p.add_argument('--full',action='store_true'); a=p.parse_args()
    try: execute(a.plan,a.fixtures,a.output,a.greycard,a.baseline,not a.full)
    except Exception as e: print('ERROR:',e,file=sys.stderr); return 2
    return 0
if __name__=='__main__': sys.exit(main())

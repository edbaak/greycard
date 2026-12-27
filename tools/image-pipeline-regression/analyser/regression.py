"""Explicitly approved, checksum-locked RGB16 regression collections."""
import json
import shutil
import tempfile
from pathlib import Path
from datetime import datetime, timezone
import numpy as np
import tifffile
from common.image import select_primary
from common.colour import check_profile
from PIL import ImageCms
from common.integrity import digest
from comparison import compare_pixels


def require(ok, message):
    if not ok:
        raise ValueError(message)


def load(p):
    return json.loads(p.read_text())


def write(p, data):
    p.write_text(json.dumps(data, indent=2, allow_nan=False)+'\n')


def separate(output, *roots):
    output = output.resolve()
    require(not output.exists(), 'Output already exists')
    for root in roots:
        root = root.resolve()
        require(not output.is_relative_to(root) and not root.is_relative_to(output), 'Output overlaps input')


def inventory(root, case_id=None):
    plan = load(root/'test-plan.json')
    report = load(root/'execution.json')
    require(plan['schema_version']=='0.7' and plan['definition']['control']=='exposure', 'Unsupported plan')
    require(report['status']=='exported' and report['smoke'] is False and report['baseline_provisional'] is False, 'Expected completed full non-provisional run')
    for name,key in [('test-plan.json','plan_sha256'),('baseline.gcp','baseline_sha256')]:
        require(digest(root/name)==report[key], 'Checksum mismatch: '+name)
    cases = {}
    for c in plan['cases']:
        if c['mode']!='automated' or (case_id is not None and c['id']!=case_id): continue
        name=Path(c['output']).name
        require(c['output']=='automated/'+name and name.endswith('.tif') and c['id']=='automated/'+name[:-4] and name not in cases, 'Invalid case identity')
        cases[name]=c
    require(bool(cases), 'Empty plan')
    entries={}
    for e in report['cases']:
        name=Path(e['id']).name+'.tif'
        require(name in cases and name not in entries, 'Unexpected or duplicate record')
        c=cases[name]
        require(e['id']==c['id'] and e['fixture']==c['fixture'] and e['value']==c['value'] and e['status']=='passed', 'Invalid case record')
        entries[name]=e
    require(set(entries)==set(cases), 'Incomplete execution records')
    require({p.name for p in (root/'recipes').iterdir()}=={n[:-4]+'.gcp' for n in cases}, 'Recipe inventory mismatch')
    base=load(root/'baseline.gcp')
    import copy
    for n,c in cases.items():
        recipe=copy.deepcopy(base); recipe['name']=n[:-4]; recipe['edit']['light']['exposure']=float(c['value'])
        require(load(root/'recipes'/(n[:-4]+'.gcp'))==recipe, 'Recipe mismatch: '+n)
    require({p.name for p in (root/'automated').iterdir()}<=set(cases), 'Unexpected export')
    return plan,report,cases,entries


def decode(path, crop):
    with tifffile.TiffFile(path) as t:
        p=select_primary(t.pages)
        if p.photometric!=2 or p.samplesperpixel!=3 or p.bitspersample!=16 or (p.imagelength,p.imagewidth)!=tuple(crop[2:]):
            return None,'Incompatible dimensions or RGB bit depth'
        if p.tags.get(274) and p.tags[274].value!=1: return None,'Incompatible orientation'
        try: check_profile(p.tags[34675].value if 34675 in p.tags else None)
        except (ValueError, OSError, TypeError, ImageCms.PyCMSError) as e: return None,'Incompatible ICC: '+str(e)
        a=p.asarray()
        if p.planarconfig==2: a=np.moveaxis(a,0,-1)
        if a.shape!=(*crop[2:],3) or a.dtype.kind!='u' or a.dtype.itemsize!=2: return None,'Incompatible decoded array'
        return a,None


def checked_image(root,name,entry,crop):
    p=root/'automated'/name
    require(digest(p)==entry['sha256'], 'Checksum mismatch: '+name)
    return decode(p,crop)


def approve(source, output, reviewer, reason):
    require(reviewer.strip() and reason.strip(), 'Reviewer and reason required')
    separate(output,source)
    plan,report,cases,entries=inventory(source)
    output.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        stage=Path(tmp)/'archive'; stage.mkdir()
        for name in ('test-plan.json','execution.json','baseline.gcp'): shutil.copyfile(source/name,stage/name)
        for folder in ('recipes','automated'):
            (stage/folder).mkdir()
        for n,c in cases.items():
            shutil.copyfile(source/'recipes'/(n[:-4]+'.gcp'),stage/'recipes'/(n[:-4]+'.gcp'))
            shutil.copyfile(source/'automated'/n,stage/'automated'/n)
            a,error=checked_image(stage,n,entries[n],plan['inputs'][c['fixture']]['crop'])
            require(error is None,error)
            del a
        inventory(stage)
        write(stage/'approval.json',dict(schema=1,status='APPROVED',reviewer=reviewer,reason=reason,approved_at=datetime.now(timezone.utc).isoformat()))
        (stage/'SHA256SUMS').write_text(''.join(f'{digest(p)}  {p.relative_to(stage).as_posix()}\n' for p in sorted(stage.rglob('*')) if p.is_file()))
        require(not output.exists(),'Output exists'); stage.rename(output)


def approved(root):
    sums={}
    for line in (root/'SHA256SUMS').read_text().splitlines():
        sha,name=line.split('  ',1)
        require(name not in sums and (root/name).resolve().is_relative_to(root.resolve()), 'Invalid archive inventory')
        require(digest(root/name)==sha,'Reference checksum mismatch: '+name)
        sums[name]=sha
    require(set(sums)=={p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file() and p!=root/'SHA256SUMS'},'Reference inventory mismatch')
    a=load(root/'approval.json')
    require(a['schema']==1 and a['status']=='APPROVED' and a['reviewer'].strip() and a['reason'].strip(),'Unapproved reference')
    return inventory(root)


def regress(reference,candidate,output,case_id=None):
    separate(output,reference,candidate)
    rows=[]; error=None
    try:
        plan,r,cases,entries=approved(reference)
        cp,cr,cc,ce=inventory(candidate,case_id)
        require(plan==cp and r['baseline_sha256']==cr['baseline_sha256'],'Incompatible plan or baseline')
        for key in ('backend','platform','settings','preset_version','processing_version'):
            require(r[key]==cr[key],'Incompatible run: '+key)
        for n,c in cases.items():
            if case_id is not None and c['id']!=case_id: continue
            crop=plan['inputs'][c['fixture']]['crop']
            try:
                a,why=checked_image(reference,n,entries[n],crop)
                require(why is None,'Invalid reference: '+str(why))
                if not (candidate/'automated'/n).is_file(): result=dict(status='FAIL',reason='Missing export')
                else:
                    b,why=checked_image(candidate,n,ce[n],crop)
                    result=dict(status='FAIL',reason=why) if why else compare_pixels(a,b)
                    del b
                del a
            except Exception as e: result=dict(status='ERROR',reason=str(e))
            rows.append(dict(filename=n,**result))
    except Exception as e: error=str(e)
    status='ERROR' if error or any(x['status']=='ERROR' for x in rows) else 'FAIL' if any(x['status']=='FAIL' for x in rows) else 'PASS'
    counts={s:sum(x['status']==s for x in rows) for s in ('PASS','FAIL','ERROR')}
    output.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        stage=Path(tmp)/'results'; stage.mkdir()
        write(stage/'regression.json',dict(status=status,error=error,counts=counts,cases=rows,reference=str(reference),candidate=str(candidate),provenance={str(p):digest(p) for p in (reference/'SHA256SUMS',candidate/'execution.json') if p.is_file()}))
        (stage/'report.md').write_text(f'# Regression: {status}\n\n'+', '.join(f'{k}: {v}' for k,v in counts.items())+'\n\n'+(error+'\n' if error else '')+'\n'.join(f"- {x['filename']}: {x['status']} — {x.get('reason',str(x.get('differing_pixels',0))+' differing pixels')}" for x in rows if x['status']!='PASS')+'\n')
        require(not output.exists(),'Output exists'); stage.rename(output)
    return {'PASS':0,'FAIL':1,'ERROR':2}[status]

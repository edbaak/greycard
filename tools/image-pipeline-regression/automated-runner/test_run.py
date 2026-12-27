import contextlib, io, json, os, sys, tempfile, unittest
from pathlib import Path
from unittest.mock import patch
import numpy as np
import tifffile
from PIL import ImageCms
import run, verify

class Tests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        self.root=Path(self.tmp.name); self.fixtures=self.root/'fixtures'; self.fixtures.mkdir()
        master=self.fixtures/'manifest.json'; master.write_text('{}')
        self.plan=dict(schema_version='0.7',definition=dict(control='exposure',export=run.EXPORT),fixture_manifest_sha256=run.digest(master),inputs={},cases=[])
        for fmt in ('dng','tiff'):
            fid=fmt+'/tonal_ramp'; image=self.fixtures/(fmt+'.raw'); image.write_bytes(b'fixture'); manifest=self.fixtures/(fmt+'.json'); manifest.write_text('{}')
            self.plan['inputs'][fid]=dict(image=image.name,manifest=manifest.name,file_sha256=run.digest(image),manifest_sha256=run.digest(manifest),crop=[0,0,4,8])
            for v in (-2,-1,0,1):
                name=f'{fmt}_{v}'.replace('-','m'); self.plan['cases'].append(dict(id='automated/'+name,output='automated/'+name+'.tif',mode='automated',fixture=fid,control='exposure',unit='EV',value=str(v)))
        self.planpath=self.root/'plan.json'; run.write(self.planpath,self.plan)
        self.base=self.root/'base.gcp'; run.write(self.base,dict(version=10,name='base',sections=['light'],edit=dict(light=dict(exposure=0,enabled=True),color=dict(enabled=False))))
        self.binary=self.root/'fake'; self.binary.write_text('#!'+sys.executable+'\n'+'''import sys, os, json
from pathlib import Path
import numpy as np, tifffile
from PIL import ImageCms
if sys.argv[1]=='--version': print('fake 1'); sys.exit(0)
assert '--cpu' in sys.argv and '--no-sidecars' in sys.argv
assert len(list(Path(sys.argv[2]).parent.iterdir()))==1
assert Path(os.environ['XDG_CONFIG_HOME'],'greycard/settings.json').exists()
v=json.loads(Path(sys.argv[5]).read_text())['edit']['light']['exposure']
profile=ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes()
tifffile.imwrite(sys.argv[3],np.full((4,8,3),int(1000+v*100),dtype=np.uint16),photometric='rgb',extratags=[(34675,'B',len(profile),profile,False)])
'''); self.binary.chmod(0o755)
    def execute(self,name='out',**kw):
        with contextlib.redirect_stdout(io.StringIO()): run.execute(self.planpath,self.fixtures,self.root/name,self.binary,**kw)
        return self.root/name
    def test_selection(self):
        self.assertEqual(len(run.prepare(self.plan,self.fixtures,True)[0]),6); self.assertEqual(len(run.prepare(self.plan,self.fixtures,False)[0]),8)
    def test_recipe(self):
        b=run.load(self.base); before=run.load(self.base); r=run.make_recipe(b,'x','1'); self.assertEqual(b,before); self.assertEqual(r['edit']['light']['exposure'],1); self.assertEqual(r['edit']['color'],b['edit']['color'])
    def test_fixture(self):
        (self.fixtures/'dng.raw').write_bytes(b'changed'); self.assertRaises(ValueError, self.execute)
    def test_missing_fixture(self):
        (self.fixtures/'dng.raw').unlink(); self.assertRaises(FileNotFoundError,self.execute)
    def test_missing_binary(self):
        self.binary.unlink(); self.assertRaises(ValueError,self.execute)
    def test_full_requires_baseline(self): self.assertRaises(ValueError,self.execute,smoke=False)
    def test_existing(self):
        (self.root/'out').mkdir(); self.assertRaises(FileExistsError,self.execute)
    def test_duplicate(self):
        self.plan['cases'].append(self.plan['cases'][0]); self.assertRaises(ValueError,run.prepare,self.plan,self.fixtures,True)
    def test_failure(self):
        self.binary.write_text('#!/bin/sh\nif [ "$1" = --version ]; then echo fake; else exit 3; fi\n'); self.assertRaises(ValueError,self.execute); r=run.load(self.root/'out/execution.json'); self.assertEqual(r['status'],'failed'); self.assertEqual(r['cases'][0]['status'],'failed')
    def test_missing_output(self):
        self.binary.write_text('#!/bin/sh\necho fake\n'); self.assertRaises(FileNotFoundError,self.execute); self.assertEqual(run.load(self.root/'out/execution.json')['status'],'failed')
    def test_invalid_output(self):
        self.binary.write_text('#!/bin/sh\nif [ "$1" = --version ]; then echo fake; else echo bad > "$3"; fi\n'); self.assertRaises(Exception,self.execute); self.assertEqual(run.load(self.root/'out/execution.json')['status'],'failed')
    def test_integration(self):
        before=run.digest(self.base); a=self.execute('a',baseline=self.base); b=self.execute('b',baseline=self.base); self.assertEqual(run.digest(self.base),before)
        report=run.load(a/'execution.json'); self.assertEqual(report['status'],'exported'); self.assertEqual(report['baseline_sha256'],run.digest(a/'baseline.gcp')); self.assertEqual(len(report['cases']),6)
        with contextlib.redirect_stdout(io.StringIO()): self.assertTrue(verify.verify(a,b))
        p=next((b/'recipes').glob('*.gcp')); r=run.load(p); r['edit']['color']['enabled']=True; run.write(p,r)
        with contextlib.redirect_stdout(io.StringIO()): self.assertFalse(verify.verify(a,b))
        p=next((b/'automated').glob('*.tif')); p.write_bytes(b'changed'); self.assertRaises(ValueError,verify.verify,a,b)

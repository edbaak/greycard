import tempfile, unittest, shutil
from pathlib import Path
import numpy as np
import tifffile
from PIL import ImageCms
from regression import approve, regress, write, load
from common.integrity import digest

class Tests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        self.root=Path(self.tmp.name); self.src=self.root/'source'; self.ref=self.root/'ref'; self.cand=self.root/'candidate'; self.out=self.root/'out'
        for d in ('automated','recipes'): (self.src/d).mkdir(parents=True)
        self.icc=ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes()
        self.a=np.full((8,8,3),1000,np.uint16)
        self.path=self.src/'automated/a.tif'; self.image(self.path,self.a)
        write(self.src/'test-plan.json',dict(schema_version='0.7',definition={'control':'exposure'},inputs={'f':{'crop':[0,0,8,8]}},cases=[dict(mode='automated',id='automated/a',output='automated/a.tif',fixture='f',value='0')]))
        write(self.src/'baseline.gcp',{'name':'base','edit':{'light':{}}})
        write(self.src/'recipes/a.gcp',{'name':'a','edit':{'light':{'exposure':0.0}}})
        write(self.src/'execution.json',dict(status='exported',smoke=False,baseline_provisional=False,plan_sha256=digest(self.src/'test-plan.json'),baseline_sha256=digest(self.src/'baseline.gcp'),backend='cpu',platform='test',settings={},preset_version=10,processing_version=17,cases=[dict(id='automated/a',fixture='f',value='0',status='passed',sha256=digest(self.path))]))
        approve(self.src,self.ref,'tester','Synthetic infrastructure test only'); shutil.copytree(self.src,self.cand)
    def image(self,p,a): tifffile.imwrite(p,a,photometric='rgb',extratags=[(34675,'B',len(self.icc),self.icc,False)])
    def change(self,a):
        p=self.cand/'automated/a.tif'; self.image(p,a); r=load(self.cand/'execution.json'); r['cases'][0]['sha256']=digest(p); write(self.cand/'execution.json',r)
    def test_equal(self): self.assertEqual(regress(self.ref,self.cand,self.out),0)
    def test_pixel(self):
        self.a[0,0,0]+=1; self.change(self.a); self.assertEqual(regress(self.ref,self.cand,self.out),1); self.assertEqual(load(self.out/'regression.json')['cases'][0]['differing_channels'],1)
    def test_missing(self):
        (self.cand/'automated/a.tif').unlink(); self.assertEqual(regress(self.ref,self.cand,self.out),1)
    def test_dimensions(self): self.change(self.a[:4]); self.assertEqual(regress(self.ref,self.cand,self.out),1)
    def test_depth(self): self.change(self.a.astype(np.uint8)); self.assertEqual(regress(self.ref,self.cand,self.out),1)
    def test_corrupt(self):
        (self.ref/'automated/a.tif').write_bytes(b'bad'); self.assertEqual(regress(self.ref,self.cand,self.out),2)
    def test_unapproved(self): self.assertEqual(regress(self.src,self.cand,self.out),2)
    def test_overwrite(self):
        with self.assertRaises(ValueError): approve(self.src,self.ref,'tester','test')
    def test_candidate_checksum(self):
        (self.cand/'automated/a.tif').write_bytes(b'bad'); self.assertEqual(regress(self.ref,self.cand,self.out),2)

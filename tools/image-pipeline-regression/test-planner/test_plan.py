import unittest
import tempfile
from pathlib import Path
import json
from plan import samples, build, publish, verify, load, digest

class Tests(unittest.TestCase):
    def test_symmetric(self):
        self.assertEqual([s['value'] for s in samples(dict(min=-4,max=4,default=0),25)], ['-4','-3','-2','-1','0','1','2','3','4'])
    def test_asymmetric(self):
        self.assertEqual([s['value'] for s in samples(dict(min=0,max=10,default=1),25)], ['0','0.25','0.5','0.75','1','3.25','5.5','7.75','10'])
    def test_one_sided(self):
        self.assertEqual(len(samples(dict(min=0,max=100,default=0),25)),5)
    def test_rounding(self):
        s=samples(dict(min=0,max=10,default=1,step=1),25)
        self.assertEqual(len(s),len({x['value'] for x in s})); self.assertIn(dict(percent=0,requested='1',value='1'),s)
    def test_dense(self):
        self.assertEqual(len(samples(dict(min=-5,max=5,default=0),1)),201)
    def test_invalid(self):
        with self.assertRaises(ValueError): samples(dict(min=0,max=10,default=11),25)
    def test_plan(self):
        with tempfile.TemporaryDirectory() as t:
            root=Path(t)/'fixtures'; root.mkdir(); config=load(Path(__file__).with_name('exposure.json')); entries=[]
            for fid in config['automated_fixtures']:
                fmt,name=fid.split('/'); image=root/(fid+('.dng' if fmt=='dng' else '.tif')); image.parent.mkdir(exist_ok=True); image.write_bytes(b'fixture'); meta=root/(fid+'.json'); crop=[0,0,1,1]; meta.write_text(json.dumps({('raw_sha256' if fmt=='dng' else 'pixel_sha256'):'hash','crop':crop,'file_sha256':digest(image)})); entries.append(dict(id=fid,format=fmt,image=str(image.relative_to(root)),manifest=str(meta.relative_to(root)),crop=crop,pixel_sha256='hash',round_trip_exact=True))
            (root/'manifest.json').write_text(json.dumps(dict(version='0.6',fixtures=entries)))
            p=build(config,root,'regression'); self.assertEqual(len(p['cases']),164); self.assertEqual(p,build(config,root,'regression')); self.assertEqual(len(build(config,root,'exhaustive')['cases']),804)
            out=Path(t)/'plan'; publish(p,out); self.assertEqual(load(out/'test-plan.json'),p)
            self.assertFalse((out/'manual').exists())
            with self.assertRaises(ValueError): publish(p,out)
            image.write_bytes(b'changed')
            with self.assertRaises(ValueError): build(config,root,'regression')

if __name__=='__main__': unittest.main()

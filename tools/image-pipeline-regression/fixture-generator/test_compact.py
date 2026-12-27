import os, tempfile, unittest
from pathlib import Path
import numpy as np
import tifffile
from compact import SIZES,write_seed
from dng_backend import pattern,metadata
from dng_fixture import calibration
class CompactTests(unittest.TestCase):
    def test_patterns(self):
        for name,shape in SIZES.items():
            a,rec=pattern(name,shape,[0,0,*shape],[1008]*4,15892,[0,1,1,2],[.51665,1,.70816]); self.assertEqual(a.shape,shape); self.assertEqual(a.dtype,np.uint16); self.assertGreaterEqual(a.min(),1008); self.assertLessEqual(a.max(),15892)
    @unittest.skipUnless(os.environ.get('DNG_TEST_TEMPLATE'),'requires template')
    def test_seed(self):
        src=Path(os.environ['DNG_TEST_TEMPLATE']); cal=calibration(src)
        with tempfile.TemporaryDirectory() as td:
            for name,shape in SIZES.items():
                a,_=pattern(name,shape,[0,0,*shape],*cal); p=Path(td)/(name+'.dng'); write_seed(src,p,a); self.assertTrue(np.array_equal(a,tifffile.imread(p))); self.assertEqual(calibration(p),cal); self.assertEqual(metadata(p)[:2],(shape,[0,0,*shape]))

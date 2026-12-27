import unittest, tempfile, json
from pathlib import Path
import numpy as np
import tifffile
from patterns import srgb_codes
from tiff_backend import generate_tiffs
from compact import SIZES
class TIFFTests(unittest.TestCase):
    def test_transfer(self):
        np.testing.assert_array_equal(srgb_codes(np.array([0,.18,1])),[0,30235,65535])
    def test_outputs(self):
        with tempfile.TemporaryDirectory() as td:
            p=Path(td); records=generate_tiffs(p)
            self.assertEqual(len(records),5)
            for name,shape in SIZES.items():
                with tifffile.TiffFile(p/(name+'.tif')) as f:
                    a=f.asarray(); self.assertEqual(a.shape,(*shape,3)); self.assertEqual(a.dtype,np.uint16); self.assertIn(34675,f.pages[0].tags)
                rec=json.loads((p/(name+'.json')).read_text())
                for patch in rec['patches']:
                    if name=='noise_patches' or 'rgb_codes' not in patch: continue
                    y,x,Y,X=patch['crop_rect']; self.assertTrue(np.all(a[y:Y,x:X]==patch['rgb_codes']))
                if name=='tonal_ramp':
                    expected=srgb_codes((np.arange(256)/255)**2)
                    np.testing.assert_array_equal(a[0,::16,0],expected)

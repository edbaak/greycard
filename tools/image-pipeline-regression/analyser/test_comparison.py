import unittest
import numpy as np
from comparison import compare_pixels

class Tests(unittest.TestCase):
    def test_equal(self):
        a=np.zeros((2,3,3),np.uint16)
        self.assertEqual(compare_pixels(a,a.copy())['status'],'PASS')
    def test_single_channel(self):
        a=np.zeros((2,2,3),np.uint16); b=a.copy(); b[0,0,1]=65535
        r=compare_pixels(b,a)
        self.assertEqual(r['status'],'FAIL')
        self.assertEqual(r['differing_pixels'],1)
        self.assertEqual(r['differing_percent'],25)
        self.assertEqual(r['max_absolute_error'],65535)
        self.assertEqual(r['mae'],65535/12)
        self.assertAlmostEqual(r['rmse'],65535/np.sqrt(12))
        self.assertEqual(r['channel_signed_mean'][1],-65535/4)
    def test_incompatible(self):
        a=np.zeros((2,2,3),np.uint16)
        for b in (a[:1],a.astype(np.uint8),a[:,:,0]):
            self.assertEqual(compare_pixels(a,b)['status'],'FAIL')

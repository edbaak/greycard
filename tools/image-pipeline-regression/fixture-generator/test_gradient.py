import unittest
import numpy as np
from dng_fixture import gradient_pattern

class GradientTests(unittest.TestCase):
    def test_neutral(self):
        a=gradient_pattern((8,20),[1008]*4,15892,[.51665,1,1,.70816])
        np.testing.assert_array_equal(a[:2,:2],[[1008,1008],[1008,1008]])
        np.testing.assert_array_equal(a[:2,-2:],[[8698,15892],[15892,11548]])
        np.testing.assert_array_equal(a[::2],np.tile(a[0],(4,1)))
        for r in range(2):
            for c in range(2): self.assertTrue(np.all(np.diff(a[r,c::2].astype(int))>=0))
    def test_sensor(self):
        a=gradient_pattern((4,20),[1008]*4,15892,[1]*4)
        np.testing.assert_array_equal(a[:,::2],a[:,1::2])
        self.assertEqual(a.max(),15892)
    def test_reference(self):
        a=gradient_pattern((4,20),[1008]*4,15892,[548,1320,1320,1027])
        self.assertEqual(a[0,-1],15892)
        self.assertEqual(a[0,-2],7187)
    def test_invalid(self):
        with self.assertRaises(ValueError): gradient_pattern((4,20),[1008]*4,15892,[0,1,1,1])
if __name__=='__main__': unittest.main()

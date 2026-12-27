import json
import os
import tempfile
import unittest
from pathlib import Path
import numpy as np
import tifffile
from compact import PAD, SIZES, write_seed
from dng_backend import padded_pattern, metadata, generate, publish
from dng_fixture import calibration, digest
from unittest.mock import patch


class RegressionTests(unittest.TestCase):
    @unittest.skipUnless(os.environ.get('DNG_TEST_TEMPLATE'), 'requires template')
    def test_reference_and_publication(self):
        src = Path(os.environ['DNG_TEST_TEMPLATE'])
        cal = calibration(src)
        reference = Path(os.environ.get('DNG_TEST_REFERENCE', '/nonexistent'))
        with tempfile.TemporaryDirectory() as td:
            out = Path(td)
            for name, shape in SIZES.items():
                a, details, h = padded_pattern(name, cal)
                interior = a[PAD:-PAD, PAD:-PAD]
                self.assertEqual(interior.shape, shape)
                self.assertEqual(digest(interior), h)
                for r in range(2):
                    for c in range(2):
                        np.testing.assert_array_equal(a[r::2,c::2], np.pad(interior[r::2,c::2], PAD//2, mode='edge'))
                if (reference / (name + '.json')).exists():
                    self.assertEqual(h, json.loads((reference / (name + '.json')).read_text())['raw_sha256'])
                p = out / 'seed.dng'
                write_seed(src, p, a, PAD)
                self.assertEqual(metadata(p)[:2], (a.shape, [PAD,PAD,*shape]))
                self.assertEqual(calibration(p), cal)
                with tifffile.TiffFile(p) as f:
                    self.assertEqual(f.pages[0].tags[254].value, 0)
            # Simulated SDK: exercises Python publication, not Adobe validation.
            def fake(cmd, log):
                import shutil
                if cmd[1] == '-dng':
                    shutil.copyfile(cmd[3], cmd[2])
                else:
                    tifffile.imwrite(cmd[2], tifffile.imread(cmd[3]))
            names = [n+e for n in SIZES for e in ('.dng','.json')] + ['manifest.json']
            with patch('dng_backend.logged_run', fake):
                generate(src, src, out, Path(__file__), names, None)
            self.assertTrue(all((out/n).exists() for n in names))
            master = json.loads((out/'manifest.json').read_text())
            self.assertEqual(len(master['fixtures']), 5)
            self.assertNotIn('50735', master['template_tags'])
            self.assertLess((out/'manifest.json').stat().st_size, 30000)

    def test_rollback(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td); staging = root/'stage'; staging.mkdir()
            (staging/'a').touch()
            with self.assertRaises(OSError):
                publish(staging, root, ['a','missing'])
            self.assertFalse((root/'a').exists())

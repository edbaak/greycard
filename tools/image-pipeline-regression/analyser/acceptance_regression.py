"""End-to-end regression CLI acceptance tests using isolated synthetic TIFFs."""
import subprocess
import sys
import unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_regression
from regression import load


class Acceptance(unittest.TestCase):
    def setUp(self):
        self.fixture = test_regression.Tests('test_equal')
        self.addCleanup(self.fixture.doCleanups)
        self.fixture.setUp()
        f = self.fixture
        # Exercise approval through the CLI, not only the fixture helper.
        f.ref = f.root / 'cli-reference'
        self.invoke(0, '--mode', 'approve', '--input', f.src,
                    '--output', f.ref, '--reviewer', 'Acceptance test',
                    '--reason', 'Synthetic infrastructure test only')

    def invoke(self, expected, *args):
        result = subprocess.run([sys.executable, str(Path(__file__).with_name('analyse.py')),
                                 *map(str, args)], capture_output=True, text=True)
        self.assertEqual(result.returncode, expected, result.stdout + result.stderr)

    def compare(self, code, reference=None):
        f = self.fixture
        self.invoke(code, '--mode', 'regression', '--reference', reference or f.ref,
                    '--input', f.cand, '--output', f.out)
        report = load(f.out / 'regression.json')
        status = {0: 'PASS', 1: 'FAIL', 2: 'ERROR'}[code]
        self.assertEqual(report['status'], status)
        self.assertTrue((f.out / 'report.md').read_text().startswith('# Regression: ' + status + '\n'))
        return report

    def test_equal(self):
        self.assertEqual(self.compare(0)['counts']['PASS'], 1)

    def test_pixel(self):
        f = self.fixture
        f.a[0, 0, 0] += 1
        f.change(f.a)
        row = self.compare(1)['cases'][0]
        for key in ('differing_pixels', 'differing_channels', 'max_absolute_error'):
            self.assertEqual(row[key], 1)

    def test_missing(self):
        (self.fixture.cand / 'automated/a.tif').unlink()
        self.assertEqual(self.compare(1)['cases'][0]['reason'], 'Missing export')

    def test_dimensions(self):
        f = self.fixture
        f.change(f.a[:4])
        self.assertIn('dimensions', self.compare(1)['cases'][0]['reason'])

    def test_depth(self):
        f = self.fixture
        f.change(f.a.astype('uint8'))
        self.assertIn('bit depth', self.compare(1)['cases'][0]['reason'])

    def test_corrupt_reference(self):
        (self.fixture.ref / 'automated/a.tif').write_bytes(b'bad')
        self.assertIn('Reference checksum mismatch', self.compare(2)['error'])

    def test_candidate_checksum(self):
        (self.fixture.cand / 'automated/a.tif').write_bytes(b'bad')
        self.assertIn('Checksum mismatch', self.compare(2)['cases'][0]['reason'])

    def test_unapproved(self):
        self.compare(2, self.fixture.src)


if __name__ == '__main__':
    unittest.main(verbosity=2)

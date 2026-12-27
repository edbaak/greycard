import json
import os
from pathlib import Path
import tempfile
import time
import unittest
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from maintenance import OWNER, eligible, mark_scratch


class Maintenance(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def report(self, name, age, evidence=None, owner=OWNER):
        p = self.root / name
        p.mkdir()
        (p / 'report.md').write_text('report')
        j = p / 'regression.json'
        j.write_text(json.dumps(dict(owner=owner, evidence=evidence, status='PASS')))
        os.utime(j, (time.time()-age, time.time()-age))
        return p

    def test_retention(self):
        old = self.report('old', 100)
        self.report('new', 0)
        self.report('evidence', 200, 'evidence')
        self.report('foreign', 300, owner='other')
        extra = self.report('extra', 400)
        (extra / 'notes').touch()
        self.assertEqual(eligible(self.root, 'reports', 1), [old])

    def test_scratch(self):
        old = self.root / 'greycard-regression-old'
        old.mkdir(); mark_scratch(old)
        os.utime(old / '.regression-owner', (0, 0))
        fresh = self.root / 'greycard-regression-fresh'
        fresh.mkdir(); mark_scratch(fresh)
        (self.root / 'greycard-regression-foreign').mkdir()
        (self.root / 'greycard-regression-link').symlink_to(old, target_is_directory=True)
        self.assertEqual(eligible(self.root, 'scratch'), [old])

    def test_invalid_policy(self):
        with self.assertRaisesRegex(ValueError, '^Retain at least one report$'):
            eligible(self.root, 'reports', 0)
        with self.assertRaisesRegex(ValueError, '^Scratch age must be at least 24 hours$'):
            eligible(self.root, 'scratch', age_hours=1)

    def test_nonregular_marker(self):
        path = self.root / 'greycard-regression-fifo'
        path.mkdir()
        if not hasattr(os, 'mkfifo'):
            self.skipTest('FIFO unavailable')
        os.mkfifo(path / '.regression-owner')
        self.assertEqual(eligible(self.root, 'scratch'), [])

    def test_dry_run_and_apply(self):
        import subprocess
        import sys
        old = self.report('old', 100)
        new = self.report('new', 0)
        script = Path(__file__).resolve().parents[1] / 'maintenance.py'
        args = [sys.executable, str(script), 'reports', str(self.root), '--retain', '1']
        subprocess.run(args, check=True, capture_output=True)
        self.assertTrue(old.exists())
        subprocess.run(args + ['--apply'], check=True, capture_output=True)
        self.assertFalse(old.exists())
        self.assertTrue(new.exists())

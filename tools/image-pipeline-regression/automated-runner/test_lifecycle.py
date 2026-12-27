import importlib.util
from pathlib import Path
import tempfile, unittest
from unittest.mock import patch
import test_run
from run import execute, load
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'analyser'))
from regression import approve
spec=importlib.util.spec_from_file_location('lifecycle',Path(__file__).resolve().parents[1]/'run-regression.py')
life=importlib.util.module_from_spec(spec); spec.loader.exec_module(life)
class Lifecycle(unittest.TestCase):
    def setUp(self):
        f=self.f=test_run.Tests('test_selection'); f.setUp(); self.addCleanup(f.doCleanups)
        f.plan['cases']=f.plan['cases'][:1]
        from run import write
        write(f.planpath,f.plan)
        execute(f.planpath,f.fixtures,f.root/'source',f.binary,f.base,False)
        self.ref=f.root/'reference'; approve(f.root/'source',self.ref,'tester','test')
    def check(self,expected,keep=False,case=None):
        f=self.f; out=f.root/'report'; scratch=f.root/'scratch'; scratch.mkdir()
        with patch.object(tempfile,'tempdir',str(scratch)):
            self.assertEqual(life.run_test(self.ref,f.fixtures,out,f.binary,case,keep),expected)
        self.assertEqual(list(scratch.iterdir()),[])
        self.assertEqual((out/'evidence').exists(),keep)
        self.assertTrue((self.ref/'SHA256SUMS').exists()); self.assertTrue(f.fixtures.exists())
        self.assertEqual(load(out/'regression.json')['status'],{0:'PASS',1:'FAIL',2:'ERROR'}[expected])
    def test_pass(self): self.check(0)
    def test_selected_evidence(self): self.check(0,True,self.f.plan['cases'][0]['id'])
    def test_failure(self):
        p=self.f.binary; p.write_text(p.read_text().replace('1000+v*100','1001+v*100')); self.check(1)
    def test_error(self):
        self.f.binary.unlink(); self.check(2)
    def test_interrupt(self):
        with patch.object(life,'execute',side_effect=KeyboardInterrupt): self.check(2)

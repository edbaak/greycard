#!/usr/bin/env python3
"""Run a frozen Greycard regression plan, retaining reports by default."""
import argparse, json, shlex, shutil, sys, tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parent
sys.path[:0]=[str(ROOT/'automated-runner'),str(ROOT/'analyser')]
# The entry point is __main__; the comparison module is imported by name.
from run import execute
from regression import approved, regress, separate, load, write
from common.integrity import digest
from maintenance import OWNER, mark_scratch

def run_test(reference, fixtures, output, binary, case_id=None, keep=False):
    reference,fixtures,output=(p.resolve() for p in (reference,fixtures,output))
    binary=str(Path(shutil.which(str(binary)) or binary).resolve())
    separate(output,reference,fixtures)
    output.mkdir(parents=True,exist_ok=False)
    command=[sys.executable,str(ROOT/'run-regression.py'),str(reference),str(fixtures),'<new-report-directory>','--greycard',str(binary)]
    with tempfile.TemporaryDirectory(prefix='greycard-regression-') as tmp:
        mark_scratch(Path(tmp))
        candidate=Path(tmp)/'candidate'
        code=2
        try:
            approved(reference)
            execute(reference/'test-plan.json',fixtures,candidate,binary,reference/'baseline.gcp',False,case_id)
            code=regress(reference,candidate,output/'comparison',case_id)
            report=load(output/'comparison/regression.json')
            shutil.move(output/'comparison/report.md',output/'report.md')
            shutil.rmtree(output/'comparison')
        except (Exception,KeyboardInterrupt) as e:
            code=2
            report=dict(status='ERROR',error=str(e) or type(e).__name__,cases=[])
            (output/'report.md').write_text('# Regression: ERROR\n\n'+report['error']+'\n')
        finally:
            report['owner']=OWNER
            report['reference']=str(reference)
            report['fixtures']=str(fixtures)
            report['selected_case']=case_id
            report['reference_checksum']=digest(reference/'SHA256SUMS') if (reference/'SHA256SUMS').is_file() else None
            if (candidate/'execution.json').is_file(): report['execution']=load(candidate/'execution.json')
            for name,key in [('test-plan.json','plan'),('baseline.gcp','preset')]:
                try: report[key]=load(reference/name)
                except (OSError,ValueError): pass
            for row in report['cases']:
                row['reproduce']=shlex.join(command+['--case','automated/'+Path(row['filename']).stem,'--keep-evidence'])
            report['reproduce']=shlex.join(command+(['--case',case_id] if case_id else [])+['--keep-evidence'])
            if keep and candidate.exists():
                shutil.move(candidate,output/'evidence'); report['evidence']='evidence'
            else: report['evidence']=None
            write(output/'regression.json',report)
            with (output/'report.md').open('a') as f:
                f.write('\nEvidence: '+('retained' if report['evidence'] else 'not retained')+'\n\nReproduce: `'+report['reproduce']+'`\n')
                for row in report['cases']:
                    if row['status']!='PASS' and row['reproduce']!=report['reproduce']: f.write('\n- `'+row['reproduce']+'`\n')
        return code

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for k in ('reference','fixtures','output'): p.add_argument(k,type=Path)
    p.add_argument('--greycard',required=True); p.add_argument('--case'); p.add_argument('--keep-evidence',action='store_true'); a=p.parse_args()
    try: return run_test(a.reference,a.fixtures,a.output,a.greycard,a.case,a.keep_evidence)
    except Exception as e: print('ERROR:',e,file=sys.stderr); return 2
if __name__=='__main__': sys.exit(main())

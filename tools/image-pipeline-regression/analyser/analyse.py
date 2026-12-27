"""Approve or compare retained execution collections."""
import argparse, sys
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from regression import approve, regress

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--mode',choices=['approve','regression'],required=True)
    for k in ('input','output'): p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--reference',type=Path); p.add_argument('--reviewer'); p.add_argument('--reason')
    a=p.parse_args()
    try:
        if a.mode=='approve':
            if not a.reviewer or not a.reason or a.reference: raise ValueError('Approval requires reviewer and reason, not reference')
            approve(a.input,a.output,a.reviewer,a.reason); return 0
        if not a.reference: raise ValueError('Reference required')
        return regress(a.reference,a.input,a.output)
    except Exception as e:
        print('ERROR:',e,file=sys.stderr); return 2
if __name__=='__main__': sys.exit(main())

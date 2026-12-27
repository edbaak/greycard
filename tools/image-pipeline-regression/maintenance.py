#!/usr/bin/env python3
"""Inspect and explicitly reclaim framework-owned reports or abandoned scratch."""
import argparse
import json
import shutil
import time
from pathlib import Path

OWNER = 'greycard-image-pipeline-regression-v1'


def mark_scratch(path):
    (path / '.regression-owner').write_text(OWNER + '\n')


def eligible(root, kind, retain=30, age_hours=24):
    if kind not in ('reports', 'scratch'):
        raise ValueError('Unknown maintenance kind')
    if kind == 'reports' and retain < 1:
        raise ValueError('Retain at least one report')
    if kind == 'scratch' and age_hours < 24:
        raise ValueError('Scratch age must be at least 24 hours')
    if root.is_symlink() or not root.is_dir():
        raise ValueError('Expected an existing, non-symlink directory')
    found = []
    for path in root.iterdir():
        if path.is_symlink() or not path.is_dir():
            continue
        try:
            if kind == 'reports':
                if {p.name for p in path.iterdir()} != {'report.md', 'regression.json'}:
                    continue
                if any(p.is_symlink() or not p.is_file() for p in path.iterdir()):
                    continue
                data = json.loads((path / 'regression.json').read_text())
                if data.get('owner') != OWNER or data.get('evidence') is not None or data.get('status') not in ('PASS', 'FAIL', 'ERROR'):
                    continue
                stamp = (path / 'regression.json').stat().st_mtime
            else:
                marker = path / '.regression-owner'
                if not path.name.startswith('greycard-regression-') or marker.is_symlink() or not marker.is_file() or marker.read_text().strip() != OWNER:
                    continue
                stamp = marker.stat().st_mtime
                if time.time() - stamp < age_hours * 3600:
                    continue
            found.append((stamp, path))
        except (OSError, ValueError, AttributeError):
            continue
    found.sort(reverse=True)
    return [p for _, p in (found[retain:] if kind == 'reports' else found)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('kind', choices=['reports', 'scratch'])
    parser.add_argument('root', type=Path)
    parser.add_argument('--retain', type=int, default=30)
    parser.add_argument('--age-hours', type=int, default=24)
    parser.add_argument('--apply', action='store_true', help='Delete listed directories; stop all framework jobs first')
    args = parser.parse_args()
    try:
        paths = eligible(args.root, args.kind, args.retain, args.age_hours)
        for path in paths:
            print(('REMOVE ' if args.apply else 'WOULD REMOVE ') + str(path))
            if args.apply:
                shutil.rmtree(path)
        print(f'{len(paths)} directories; '+('removed' if args.apply else 'dry run'))
        return 0
    except (OSError, ValueError) as exc:
        print(f'ERROR: {exc}')
        return 2


if __name__ == '__main__':
    raise SystemExit(main())

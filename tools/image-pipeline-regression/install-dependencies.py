#!/usr/bin/env python3
"""Install the dependencies declared in pyproject.toml into this Python environment."""
import subprocess
import sys
import tomllib
from pathlib import Path

if __name__ == '__main__':
    with Path(__file__).with_name('pyproject.toml').open('rb') as source:
        dependencies = tomllib.load(source)['project']['dependencies']
    raise SystemExit(subprocess.call([sys.executable, '-m', 'pip', 'install', *dependencies]))

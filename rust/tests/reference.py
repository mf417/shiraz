#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Run differential tests against the last pre-cutover revision, offline.

The reference is test input. It never lives in the working tree, Cargo
workspace, installed runtime, or a release artifact.
"""

import argparse
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
BASELINE = '7a96b372c01db4f8dcebaddb55336564b21c5ac3'


def materialize(directory):
    """Expand only the historical host modules and fixture helpers."""
    with tempfile.TemporaryFile() as output:
        archive = subprocess.run(
            [
                'git',
                'archive',
                BASELINE,
                'src/shiraz',
                'bin',
                'config',
                'tests/*.py',
                'tests/fixtures',
            ],
            cwd=ROOT,
            stdout=output,
        )
        if archive.returncode:
            raise SystemExit(
                f'Reference checks need Git revision {BASELINE}. Fetch its history first.'
            )
        output.seek(0)
        with tarfile.open(fileobj=output) as source:
            source.extractall(directory, filter='data')
    # Both sides must report the version being tested.
    (directory / 'VERSION').write_bytes((ROOT / 'VERSION').read_bytes())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('suite', choices=('parity', 'e2e'))
    parser.add_argument('args', nargs=argparse.REMAINDER, help='Test runner arguments')
    options = parser.parse_args()
    for variable in (
        'SHIRAZ_TEST_DELTACHAT_APK',
        'SHIRAZ_TEST_OSMAND_APK',
        'SHIRAZ_TEST_OSMAND_NATIVE_SPLIT',
    ):
        if variable in os.environ:
            path = Path(os.environ[variable]).resolve()
            if not path.is_file():
                parser.error(f'{variable} must point to an APK file')
            # Cargo tests and the CLI run in different working directories.
            os.environ[variable] = str(path)
    if (
        'SHIRAZ_TEST_OSMAND_NATIVE_SPLIT' in os.environ
        and 'SHIRAZ_TEST_OSMAND_APK' not in os.environ
    ):
        parser.error('SHIRAZ_TEST_OSMAND_NATIVE_SPLIT requires SHIRAZ_TEST_OSMAND_APK')
    tests = ROOT / 'rust/tests'
    if options.suite == 'e2e':
        commands = [[tests / 'e2e/runner.py', '--mode', 'rust', *options.args]]
    else:
        commands = [[p, *options.args] for p in sorted((tests / 'parity').glob('part*.py'))]
    with tempfile.TemporaryDirectory(prefix='shiraz-reference-') as tmp:
        directory = Path(tmp)
        materialize(directory)
        paths = directory / 'src', directory / 'tests', ROOT / 'scripts'
        env = dict(
            os.environ,
            SHIRAZ_TEST_REFERENCE=tmp,
            PYTHONPATH=os.pathsep.join(map(str, paths)),
            PYTHONDONTWRITEBYTECODE='1',
        )
        for command in commands:
            print(f'==> {command[0].name}', flush=True)
            result = subprocess.run(
                [sys.executable, '-X', 'faulthandler', *command], cwd=ROOT, env=env
            )
            if result.returncode:
                raise SystemExit(result.returncode)


if __name__ == '__main__':
    main()

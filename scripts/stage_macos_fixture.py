# SPDX-License-Identifier: GPL-3.0-only
"""Put the same Rust-generated payload in both macOS embedding test layouts."""

import argparse
import json
from pathlib import Path
import shutil

from shiraz_build.cli import output, write_properties


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('apk', type=Path)
    parser.add_argument('destinations', nargs='+', type=Path)
    args = parser.parse_args()
    payload = json.loads(output('pkg', 'prepare', '--apk', args.apk, '--arch', 'aarch64'))
    for dest in args.destinations:
        dest.mkdir(parents=True, exist_ok=True)
        write_properties(dest, payload)
        shutil.copyfile(args.apk, dest / 'original.apk')


if __name__ == '__main__':
    main()

#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Real APK relayout within size buckets and recreation across qualifier boundaries."""

import hashlib
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main():
    from shiraz_build.cli import run_fixture

    os.environ.update(
        SDL_VIDEODRIVER='dummy', SDL_RENDER_DRIVER='software', SHIRAZ_AUDIO_DEVICE='null'
    )
    # Exercise free-size Wayland geometry even with SDL's headless test driver.
    os.environ['SHIRAZ_WINDOW_ASPECT'] = 'free'
    for key in list(os.environ):
        if key.startswith('SHIRAZ_FIXTURE_'):
            del os.environ[key]
    apk = ROOT / 'build/apk-fixture/fixture.apk'
    digest = hashlib.sha256(apk.read_bytes()).hexdigest()
    target = 'org.shiraz.fixture.BucketResizeActivity'
    snapshot = ROOT / 'build/bucket-resize.ppm'
    run = run_fixture(apk, target, 60, snapshot)
    output = (run / 'stdout.log').read_text()
    if 'BUCKET_RESIZE_RELAYOUT_RECREATION_AND_INPUT_OK' not in output.splitlines():
        raise SystemExit('Bucket resize activity failed; inspect ' + str(run))
    expected = b'P6\n119 167\n255\n' + b'\0\0\xff' * (119 * 167)
    if snapshot.read_bytes() != expected:
        raise SystemExit('Final bucket-resize geometry/pixels differ')
    if hashlib.sha256(apk.read_bytes()).hexdigest() != digest:
        raise SystemExit('Fixture APK changed')
    print('BUCKET_RESIZE_APK_OK')


if __name__ == '__main__':
    main()

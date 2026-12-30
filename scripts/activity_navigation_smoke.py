#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Real APK/ART/SDL activity launch, covered resize, Back and input integration."""

import hashlib
import os
from pathlib import Path
from shiraz_build.cli import run_fixture

ROOT = Path(__file__).resolve().parents[1]
os.environ.update(SDL_VIDEODRIVER='dummy', SDL_RENDER_DRIVER='software', SHIRAZ_AUDIO_DEVICE='null')
apk = ROOT / 'build/apk-fixture/fixture.apk'
digest = hashlib.sha256(apk.read_bytes()).hexdigest()
for suffix in ('', '$Handled'):
    target = 'org.shiraz.fixture.NavigationActivity' + suffix
    snapshot = ROOT / ('build/navigation' + suffix + '.ppm')
    run = run_fixture(apk, target, 60, snapshot)
    output = (run / 'stdout.log').read_text()
    for stream in ('stdout', 'stderr'):
        (ROOT / ('build/navigation' + suffix + '-' + stream + '.log')).write_bytes(
            (run / (stream + '.log')).read_bytes()
        )
    if 'NAVIGATION_RUNNER_OK' not in output.splitlines():
        raise SystemExit('Activity navigation failed: ' + target)
    if snapshot.read_bytes() != b'P6\n160 96\n255\n' + b'\0\0\xff' * (160 * 96):
        raise SystemExit('Returned activity pixels/geometry differ')
    print('ACTIVITY_NAVIGATION_OK ' + target)

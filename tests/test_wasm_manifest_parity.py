# SPDX-License-Identifier: GPL-3.0-only
"""Cross-check serialized launch metadata across native and browser targets."""

import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from package_fixtures import apk

ROOT = Path(__file__).resolve().parents[1]
VERSION = (ROOT / 'VERSION').read_text().strip()


class BrowserMetadataTests(unittest.TestCase):
    def compare_metadata(self, path, output):
        subprocess.run(
            ['node', 'landing/scripts/builder.mjs', 'inspect', '-', path, VERSION, output],
            cwd=ROOT,
            check=True,
        )
        browser = json.loads(output.read_text())
        native = json.loads(
            subprocess.check_output(
                [
                    ROOT / 'build/bin/shiraz-cli',
                    'pkg',
                    'prepare',
                    '--apk',
                    path,
                    '--arch',
                    'aarch64',
                ],
                cwd=ROOT,
            )
        )
        self.assertEqual(browser['sha256'], hashlib.sha256(path.read_bytes()).hexdigest())
        self.assertEqual(browser['sha256'], native['apk_sha256'])
        self.assertEqual(browser['label'], native['title'])
        for key in (
            'application_properties',
            'launch_properties',
            'package',
            'activity',
            'application',
            'version',
            'architecture',
            'min_sdk',
            'native',
        ):
            self.assertEqual(browser[key], native[key], key)

    def test_metadata(self):
        with tempfile.TemporaryDirectory() as temp:
            path = apk(Path(temp) / 'fixture.apk')
            self.compare_metadata(path, Path(temp) / 'meta.json')

    def test_binary_manifest_with_resources(self):
        path = ROOT / 'build/apk-fixture/fixture.apk'
        if not path.exists():
            self.skipTest('Build the binary manifest fixture with make apk-fixture')
        with tempfile.TemporaryDirectory() as temp:
            self.compare_metadata(path, Path(temp) / 'meta.json')


if __name__ == '__main__':
    unittest.main()

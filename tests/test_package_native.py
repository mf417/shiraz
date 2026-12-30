# SPDX-License-Identifier: GPL-3.0-only
"""Validate the APK checks used by AppImage and Flatpak from the public CLI."""

import json
from pathlib import Path
import tempfile
import unittest
import warnings
import zipfile

from package_fixtures import apk, elf
from shiraz_build.cli import output, prepare


class PackageNativeTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.path = self.root / 'input.apk'
        self.dest = self.root / 'native files'

    def payload(self, *args):
        return json.loads(output('pkg', 'prepare', '--apk', self.path, *args))

    def test_select_matching_cpu_and_write_properties(self):
        apk(self.path, [('lib/arm64-v8a/libfoo.so', elf(183)), ('lib/x86_64/libfoo.so', elf(62))])
        version = Path(__file__).resolve().parents[1].joinpath('VERSION').read_text().strip()
        meta = prepare(self.path, 'x86_64', version, 32, self.dest, aot=True, name='Demo')
        self.assertEqual(meta['native_abi'], 'x86_64')
        self.assertEqual(meta['title'], 'Demo')
        self.assertEqual(meta['activity'], 'org.example.app.MainActivity')
        self.assertIn('aot=true\n', meta['launch_properties'])
        self.assertNotIn('sourceDir=', meta['application_properties'])
        self.assertEqual((self.dest / 'libfoo.so').read_bytes(), elf(62))
        self.assertEqual(meta['native_payload'][0]['apk_entry'], 'lib/x86_64/libfoo.so')
        with self.assertRaises(RuntimeError):
            self.payload('--arch', 'x86_64', '--native-dir', self.dest)
        self.assertEqual((self.dest / 'libfoo.so').read_bytes(), elf(62))

    def test_sdk_compatibility_and_disabled_activities(self):
        for sdk in (27, 32, 33):
            apk(self.path, minimum=sdk)
            self.assertEqual(self.payload('--runtime-api', str(sdk))['min_sdk'], sdk)
            with self.assertRaisesRegex(RuntimeError, 'minSdk'):
                self.payload('--runtime-api', str(sdk - 1))
        for options in (dict(enabled='false'), dict(launcher=False), dict(package='../../bad')):
            apk(self.path, **options)
            with self.assertRaises(RuntimeError):
                self.payload()

    def test_arm64_native_or_digitalis(self):
        apk(self.path, [('lib/arm64-v8a/libfoo.so', elf(183))])
        self.assertFalse(self.payload('--arch', 'aarch64')['digitalis'])
        self.assertTrue(self.payload('--arch', 'x86_64', '--digitalis')['digitalis'])
        for arch in ['unknown', 'x86_64']:
            with self.assertRaises(RuntimeError):
                self.payload('--arch', arch)
        apk(self.path, [('lib/armeabi-v7a/libfoo.so', elf(40))])
        with self.assertRaises(RuntimeError):
            self.payload('--arch', 'x86_64', '--digitalis')

    def test_reject_unsafe_names_symlinks_invalid_and_mismatched_elf(self):
        valid = 'lib/x86_64/libfoo.so'
        symlink = zipfile.ZipInfo(valid)
        symlink.external_attr = 0o120777 << 16
        for entries in (
            [('lib/x86_64/../libbad.so', elf(62))],
            [('lib/x86_64/libc.so', elf(62))],
            [('lib/x86_64/libjni graphics.so', elf(62))],
            [(symlink, elf(62))],
            [(valid, elf(62))] * 2,
            [(valid, elf(183))],
            [(valid, elf(62)[:20])],
            [(valid, b'invalid')],
        ):
            with self.subTest(entry=entries[0][0]), warnings.catch_warnings():
                warnings.filterwarnings('ignore', 'Duplicate name', UserWarning)
                apk(self.path, entries)
                with self.assertRaises(RuntimeError):
                    self.payload('--arch', 'x86_64', '--native-dir', self.dest)
                self.assertFalse(self.dest.exists())

    def test_library_count_applies_to_the_selected_abi(self):
        slots = [(f'lib/x86_64/lib{i}.so', elf(62)) for i in range(512)]
        apk(self.path, [*slots, ('lib/arm64-v8a/libother.so', elf(183))])
        selected = self.payload('--arch', 'x86_64')
        self.assertEqual(len(selected['native_payload']), 512)

        apk(self.path, [*slots, ('lib/x86_64/libextra.so', elf(62))])
        with self.assertRaisesRegex(RuntimeError, 'native library count exceeds 512'):
            self.payload('--arch', 'x86_64', '--native-dir', self.dest)
        self.assertFalse(self.dest.exists())

    def test_existing_directory_or_symlink_remains_untouched(self):
        apk(self.path, [('lib/x86_64/libfoo.so', elf(62))])
        self.dest.symlink_to(self.root, target_is_directory=True)
        with self.assertRaises(RuntimeError):
            self.payload('--arch', 'x86_64', '--native-dir', self.dest)
        self.assertFalse((self.root / 'libfoo.so').exists())

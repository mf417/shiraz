# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the products as installed, with no source modules or toolchain on PATH."""

from hashlib import sha256
from itertools import pairwise
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile

from package_fixtures import apk, elf, minimal_dex

ROOT = Path(__file__).resolve().parents[1]
TOOLS = ROOT / 'build/bin'
VERSION = (ROOT / 'VERSION').read_text().strip()


class ProductBuildPaths(unittest.TestCase):
    def test_native_web_wasm_and_standalone_share_the_cargo_cache(self):
        for cache in (Path('local builds/Cargo cache'), ROOT / 'other builds/Cargo cache'):
            with self.subTest(cache=cache):
                commands = subprocess.check_output(
                    [
                        'make',
                        '-n',
                        'products',
                        'rust-standalone-bins',
                        'RUST_PROFILE=debug',
                        f'CARGO_TARGET_DIR={cache}',
                    ],
                    cwd=ROOT,
                    text=True,
                    timeout=30,
                )
                args = shlex.split(commands.replace('\\\n', ' '))
                expected = ROOT / cache
                targets = {value for flag, value in pairwise(args) if flag == '--target-dir'}
                self.assertEqual(targets, {str(expected)})
                self.assertIn(str(expected / 'debug/shiraz-web'), args)
                self.assertIn(
                    str(expected / 'wasm32-unknown-unknown/release/shiraz_builder_wasm.wasm'), args
                )


class RustProducts(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix='shiraz product tests ')
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        self.env = {
            'HOME': directory.name,
            'PATH': '/usr/bin:/bin',
            'XDG_CACHE_HOME': str(self.work / 'cache'),
            'XDG_STATE_HOME': str(self.work / 'state'),
            'XDG_DATA_HOME': str(self.work / 'data'),
        }

    def invoke(self, *args, **env):
        return subprocess.run(
            args, cwd=self.work, env={**self.env, **env}, timeout=15, capture_output=True, text=True
        )

    def success(self, *args):
        result = self.invoke(*args)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def test_source_launchers_work_from_outside_checkout(self):
        cli = ROOT / 'bin/shiraz'
        self.assertEqual(self.success(cli, '--version').strip(), f'Shiraz {VERSION}')
        for alias, command in (
            ('ctl', 'ctl'),
            ('daemon', 'daemon'),
            ('install-apk', 'install-app'),
            ('launch', 'launch-app'),
        ):
            with self.subTest(alias=alias):
                wrapper = cli.with_name('shiraz-' + alias)
                self.assertEqual(
                    self.success(wrapper, '--help'), self.success(cli, command, '--help')
                )
        fixture = apk(self.work / 'app with spaces.apk', [('classes.dex', minimal_dex())])
        for level in (27, 32, 33):
            report = json.loads(self.success(cli, 'inspect', fixture, '--use-sdk', str(level)))
            self.assertEqual(report['sdk']['selected'], level)
            self.assertEqual(report['manifest']['package'], 'org.example.app')

    def test_plan_streams_the_same_inspection_from_outside_checkout(self):
        cli = ROOT / 'bin/shiraz'
        fixture = apk(self.work / 'sample.apk', [('classes.dex', minimal_dex())])
        for level in (None, *range(27, 34)):
            with self.subTest(sdk=level):
                sdk = ['--use-sdk', str(level)] if level else []
                report = json.loads(self.success(cli, 'inspect', fixture, *sdk))
                plan = json.loads(self.success(cli, 'plan', fixture, '--output', '-', *sdk))
                self.assertEqual(plan.pop('packaging')['bundled_api'], 32)
                self.assertEqual(plan, report)
        self.assertFalse((self.work / '-').exists())

    def test_inspect_and_plan_validate_configuration_splits(self):
        cli = TOOLS / 'shiraz-cli'
        (self.work / 'VERSION').write_text(VERSION)
        build = self.work / 'build'
        build.mkdir()
        base = apk(build / 'base.apk', [('classes.dex', minimal_dex())])

        def split(name, entry, data, *, package='org.example.app'):
            path = build / f'{name}.apk'
            with zipfile.ZipFile(path, 'w') as archive:
                archive.writestr(
                    'AndroidManifest.xml',
                    f'''<manifest xmlns:android="http://schemas.android.com/apk/res/android"
                       package="{package}" split="{name}">
                       <application android:hasCode="false"/>
                       </manifest>''',
                )
                archive.writestr(entry, data)
            return path

        lib = 'lib/arm64-v8a/libsample.so'
        native = split('config.arm64_v8a', lib, elf(183))
        lang = split('config.en', 'resources.arsc', b'fixture')
        density = split('config.mdpi', 'resources.arsc', b'fixture')
        inputs = ['--native-split', native, '--resource-split', density, '--resource-split', lang]
        report = json.loads(self.success(cli, 'inspect', base, *inputs))
        self.assertEqual(report['native_abis'], [])
        self.assertEqual(
            [part['name'] for part in report['splits']], [p.stem for p in (native, lang, density)]
        )
        first = report['splits'][0]
        self.assertNotIn('path', first)
        self.assertEqual(first['native_abis'], ['arm64-v8a'])
        self.assertEqual(first['native_libraries'][0]['name'], lib)
        plan = json.loads(self.success(cli, 'plan', base, *inputs, '--output', '-'))
        self.assertFalse(plan.pop('packaging')['supported'])
        self.assertEqual(report, plan)
        for part, file in zip(report['splits'], (native, lang, density), strict=True):
            digest = sha256(file.read_bytes()).hexdigest()
            self.assertEqual(part['apk_sha256'], digest)
            self.assertNotEqual(
                self.invoke(cli, 'plan', base, *inputs, '--output', file).returncode, 0
            )
            self.assertEqual(sha256(file.read_bytes()).hexdigest(), digest)

        foreign = split('config.foreign', lib, elf(183), package='org.example.other')
        code = split('config.code', 'classes.dex', minimal_dex())
        for args, reason in (
            (['--native-split', foreign], 'package/version'),
            (['--native-split', code], 'Unexpected code'),
            (['--resource-split', native], 'Unexpected code'),
            (['--resource-split', lang] * 2, 'Duplicate APK split name'),
            (['--resource-split', lang] * 33, 'Too many resource splits'),
        ):
            with self.subTest(reason=reason):
                result = self.invoke(cli, 'inspect', base, *args)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)

    @unittest.skipUnless(sys.platform == 'linux', 'Linux display label cache')
    def test_label_cache_tracks_the_open_file_and_ignores_corruption(self):
        cli = TOOLS / 'shiraz-cli'
        target = self.work / 'sample.apk'

        def write_label(path, text):
            with zipfile.ZipFile(path, 'w') as archive:
                archive.writestr(
                    'AndroidManifest.xml',
                    f'''<manifest xmlns:android="http://schemas.android.com/apk/res/android"
                       package="org.example.app"><application android:label="{text}"/></manifest>''',
                )

        def label(*args, **env):
            result = self.invoke(cli, 'label', *args, target, **env)
            self.assertEqual(result.returncode, 0, result.stderr)
            return json.loads(result.stdout)['label']

        cache = self.work / 'cache/shiraz/labels'
        write_label(target, 'First')
        original = target.stat()
        self.assertEqual(label(SHIRAZ_FAST_INSPECT='0'), 'First')
        self.assertFalse(cache.exists())
        self.assertEqual(label(), 'First')
        (entry,) = cache.iterdir()
        self.assertEqual(entry.stat().st_mode & 0o777, 0o400)
        stored = entry.read_bytes()
        self.assertTrue(stored.endswith(b'First'))
        self.assertEqual(label('--'), 'First')
        entry.chmod(0o600)
        entry.write_bytes(stored[:-5] + b'Wrong')
        entry.chmod(0o400)
        self.assertEqual(label(), 'First')
        self.assertEqual(entry.read_bytes(), stored)

        # Both an in-place edit and an atomic replacement have the same size
        # and modification time as the original archive.
        for path, text in ((target, 'Other'), (self.work / 'new.apk', 'Third')):
            write_label(path, text)
            os.utime(path, ns=(original.st_atime_ns, original.st_mtime_ns))
            if path != target:
                path.replace(target)
            self.assertEqual(target.stat().st_size, original.st_size)
            self.assertEqual(label(), text)

        target.unlink()
        self.assertNotEqual(self.invoke(cli, 'label', target).returncode, 0)

    def test_plan_file_permissions_and_input_protection(self):
        cli = TOOLS / 'shiraz-cli'
        (self.work / 'VERSION').write_text(VERSION)
        build = self.work / 'build'
        build.mkdir()
        fixture = apk(build / 'sample.apk', [('classes.dex', minimal_dex())])
        original = fixture.read_bytes()
        dest = build / 'reports/sample.json'
        args = [cli, 'plan', fixture, '--use-sdk', '33', '--output']
        self.success(*args, dest)
        self.assertEqual(dest.read_text(), self.success(*args, '-'))
        if sys.platform != 'win32':
            self.assertEqual(dest.stat().st_mode & 0o777, 0o600)
        outside = self.work / 'outside.json'
        for path in (fixture, outside, build / '../outside.json'):
            self.assertNotEqual(self.invoke(*args, path).returncode, 0)
        if sys.platform != 'win32':
            link = build / 'link'
            link.symlink_to(outside)
            self.assertNotEqual(self.invoke(*args, link).returncode, 0)
            link.unlink()
            link.hardlink_to(fixture)
            self.success(*args, link)
            self.assertEqual(link.read_bytes(), dest.read_bytes())
        self.assertFalse(outside.exists())
        self.assertEqual(fixture.read_bytes(), original)

    def test_missing_daemon_never_runs_an_older_installation_on_path(self):
        isolated = self.work / 'isolated'
        isolated.mkdir()
        cli = isolated / 'shiraz-cli'
        shutil.copy2(TOOLS / cli.name, cli)
        # A previous installation on PATH would succeed if it were selected.
        stale = self.work / 'shiraz-daemon'
        stale.write_text('#!/bin/sh\necho old-daemon\n')
        stale.chmod(0o700)
        result = self.invoke(cli, 'daemon', '--version', PATH=str(self.work))
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn('old-daemon', result.stdout)
        self.assertIn(str(isolated / 'shiraz-daemon'), result.stderr)
        (isolated / 'shiraz-daemon').hardlink_to(cli)
        loop = self.invoke(cli, 'daemon', '--version', PATH=str(self.work))
        self.assertNotEqual(loop.returncode, 0)
        self.assertIn('recursive', loop.stderr)

    @unittest.skipUnless(sys.platform == 'linux', 'Freedesktop launcher')
    def test_desktop_shortcut_runs_this_cli_from_an_unrelated_directory(self):
        folder = self.work / 'apps'
        fixture = apk(self.work / 'example.apk', [('classes.dex', minimal_dex())])
        result = json.loads(
            self.success(
                ROOT / 'bin/shiraz', 'install-desktop', fixture, '--applications-dir', folder
            )
        )
        desktop = Path(result['launcher']).read_text()
        self.assertIn(f'Exec="{TOOLS / "shiraz-cli"}" "run" ', desktop)
        self.assertIn(f'"{fixture}"', desktop)

    def test_job_service_uses_exact_installed_binary(self):
        cli = TOOLS / 'shiraz-cli'
        unit = self.success(cli, 'job-service-unit', '--registry', self.work / 'registry')
        self.assertIn(f'ExecStart=:"{cli}" serve-jobs', unit)
        self.assertNotIn('PYTHONPATH', unit)

    def test_web_refuses_missing_sibling_even_with_runner_override(self):
        web = self.work / 'shiraz-web'
        shutil.copy2(TOOLS / 'shiraz-web', web)
        self.assertEqual(self.success(web, '--version').strip(), f'shiraz-web {VERSION}')
        result = self.invoke(
            web, '--listen', '127.0.0.1:0', '--root', self.work, SHIRAZ_RUNNER='/bin/true'
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(str(self.work / 'shiraz-cli'), result.stderr)

    @unittest.skipUnless(sys.platform == 'linux', 'Linux launcher preloads')
    def test_both_preload_orders_can_read_the_sandbox_plan(self):
        process = ROOT / 'build/libshiraz-android-process.so'
        fonts = ROOT / 'build/libshiraz-android-fonts.so'
        for first, second in ((process, fonts), (fonts, process)):
            with self.subTest(first=first):
                # Using the version file forces open64 and JSON parsing, then a
                # deterministic rejection before any kernel policy is applied.
                result = self.invoke(
                    TOOLS / 'shiraz-sandbox-exec',
                    ROOT / 'VERSION',
                    '--',
                    '/bin/false',
                    LD_LIBRARY_PATH=str(first.parent),
                    LD_PRELOAD=f'{first.name}:{second.name}',
                )
                self.assertEqual(result.returncode, 126, result.stderr)
                self.assertIn('invalid plan JSON', result.stderr)
                self.assertNotIn('cannot be preloaded', result.stderr)


if __name__ == '__main__':
    unittest.main()

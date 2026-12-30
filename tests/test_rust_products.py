# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the products as installed, with no source modules or toolchain on PATH."""

from itertools import pairwise
import json
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest

from package_fixtures import apk, minimal_dex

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

# SPDX-License-Identifier: GPL-3.0-only
"""Unit tests for scripts/benchmark_startup.py."""

from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parents[1] / 'scripts'
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import benchmark_startup  # noqa: E402


class BenchmarkStartupTest(unittest.TestCase):
    def test_parse_first_frame_marker(self):
        self.assertTrue(
            benchmark_startup.parse_first_frame_marker(
                'SHIRAZ_DRAW_TIMING draw_ms=19 setup_ms=1 layout_ms=0'
            )
        )
        self.assertFalse(benchmark_startup.parse_first_frame_marker('SHIRAZ_FRAME_TIMING draw=0'))
        self.assertFalse(benchmark_startup.parse_first_frame_marker(''))

    def test_summarize_samples_empty_single_and_multi(self):
        self.assertEqual(
            benchmark_startup.summarize_samples([]),
            {'count': 0, 'min_ms': None, 'median_ms': None, 'p95_ms': None, 'max_ms': None},
        )
        self.assertEqual(
            benchmark_startup.summarize_samples([42.356]),
            {'count': 1, 'min_ms': 42.36, 'median_ms': 42.36, 'p95_ms': 42.36, 'max_ms': 42.36},
        )
        multi = benchmark_startup.summarize_samples([100.0, 20.0, 40.0, 60.0])
        self.assertEqual(multi['count'], 4)
        self.assertEqual(multi['min_ms'], 20.0)
        self.assertEqual(multi['median_ms'], 50.0)
        self.assertEqual(multi['p95_ms'], 94.0)
        self.assertEqual(multi['max_ms'], 100.0)

    def test_parse_args_defaults_and_headless(self):
        defaults = benchmark_startup.parse_args(['--apk', 'context/apks/F-Droid.apk'])
        self.assertEqual(defaults.apk, Path('context/apks/F-Droid.apk'))
        self.assertEqual(defaults.mode, 'all')
        self.assertEqual(defaults.runs, 3)
        self.assertEqual(defaults.frames, 3)
        self.assertEqual(defaults.width, 360)
        self.assertEqual(defaults.height, 640)
        self.assertEqual(defaults.timeout, 60.0)
        self.assertFalse(defaults.headless)
        self.assertIsNone(defaults.output)

        custom = benchmark_startup.parse_args(
            [
                '--apk',
                'foo.apk',
                '--mode',
                'warm-pool',
                '--runs',
                '2',
                '--frames',
                '5',
                '--timeout',
                '90',
                '--headless',
                '--output',
                'build/out.json',
            ]
        )
        self.assertEqual(custom.mode, 'warm-pool')
        self.assertEqual(custom.runs, 2)
        self.assertEqual(custom.frames, 5)
        self.assertEqual(custom.timeout, 90.0)
        self.assertTrue(custom.headless)
        self.assertEqual(custom.output, Path('build/out.json'))

    def test_benchmark_supports_every_runtime_profile(self):
        for sdk in range(27, 34):
            with self.subTest(sdk=sdk):
                args = benchmark_startup.parse_args(['--apk', 'app.apk', '--use-sdk', str(sdk)])
                self.assertEqual(args.use_sdk, sdk)

    def test_output_must_not_overwrite_an_apk(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / 'app.apk'
            apk.write_bytes(b'original')
            output = apk.with_suffix('.json')
            output.hardlink_to(apk)
            with mock.patch('sys.stderr'), self.assertRaises(SystemExit) as error:
                benchmark_startup.parse_args(['--apk', str(apk), '--output', str(output)])
            self.assertEqual(error.exception.code, 2)
            self.assertEqual(apk.read_bytes(), b'original')

    def test_cold_cache_is_disposable_and_warm_samples_reuse_the_prime(self):
        report = {'manifest': {'package': 'org.example'}, 'apk_sha256': 'a' * 64, 'native_abis': []}
        caches = []

        def launch(_apk, _args, env):
            cache = Path(env['XDG_CACHE_HOME'])
            self.assertEqual(cache.parent, Path(env['SHIRAZ_DATA_ROOT']))
            marker = cache / 'primed'
            caches.append(marker.exists())
            marker.touch()
            return {'first_frame_ms': 1, 'exit_ms': 2, 'error': None}

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'VERSION').write_text('0.1.0')
            with (
                mock.patch.object(benchmark_startup, 'ROOT', root),
                mock.patch.object(benchmark_startup, 'inspect_apk', return_value=report),
                mock.patch.object(benchmark_startup, '_run_cli_launch', side_effect=launch),
            ):
                for mode in ('cold', 'warm'):
                    args = benchmark_startup.parse_args(
                        ['--apk', 'app.apk', '--mode', mode, '--runs', '2']
                    )
                    benchmark_startup.run_benchmark(args)
                    self.assertFalse(any((root / 'build/benchmarks').iterdir()))
            self.assertEqual(caches, [False, False, False, True, True])

    def test_benchmarks_never_move_live_data_or_logs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in (
                'build/runs/live/log',
                'data/apps/pkg/db.sqlite',
                'build/shiraz-framework.jar',
            ):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b'original')
            staged = root / 'scratch'
            env = benchmark_startup.stage_runtime(root, staged)
            self.assertEqual(env['SHIRAZ_DATA_ROOT'], str(staged))
            self.assertFalse((staged / 'data').exists())
            self.assertFalse((staged / 'build/runs').exists())
            self.assertEqual((staged / 'build/shiraz-framework.jar').read_bytes(), b'original')
            self.assertEqual((root / 'data/apps/pkg/db.sqlite').read_bytes(), b'original')
            self.assertEqual((root / 'build/runs/live/log').read_bytes(), b'original')


if __name__ == '__main__':
    unittest.main()

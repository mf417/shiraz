#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Measure first draw on cold and cached launches and presentation on resident launches."""

from __future__ import annotations

import argparse
import json
import math
import os
from pathlib import Path
import platform
import selectors
import signal
import statistics
import subprocess
import tempfile
import time
from typing import Dict, List, Optional, Sequence

from shiraz_build.bench import stage_runtime
from shiraz_build.cli import CLI, inspect_apk

ROOT = Path(__file__).resolve().parents[1]


def parse_first_frame_marker(line: str) -> bool:
    """Return True when a runtime log line reports first drawn frame timing."""
    return 'SHIRAZ_DRAW_TIMING' in line


def summarize_samples(values: Sequence[float]) -> Dict[str, Optional[float]]:
    """Compute min, median, linear-interpolated p95, and max for millisecond samples."""
    ordered = sorted(float(value) for value in values)
    count = len(ordered)
    if count == 0:
        return {'count': 0, 'min_ms': None, 'median_ms': None, 'p95_ms': None, 'max_ms': None}
    pos = 0.95 * (count - 1)
    lo = math.floor(pos)
    hi = math.ceil(pos)
    frac = pos - lo
    p95 = ordered[lo] + (ordered[hi] - ordered[lo]) * frac
    return {
        'count': count,
        'min_ms': round(ordered[0], 2),
        'median_ms': round(statistics.median(ordered), 2),
        'p95_ms': round(p95, 2),
        'max_ms': round(ordered[-1], 2),
    }


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    """Parse CLI arguments for the startup latency benchmark."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--apk', type=Path, required=True, help='Path to target APK file')
    parser.add_argument(
        '--mode',
        choices=('cold', 'warm', 'warm-pool', 'all'),
        default='all',
        help='Benchmark mode to execute',
    )
    parser.add_argument('--use-sdk', type=int, choices=range(27, 34), default=32)
    parser.add_argument('--runs', type=int, default=3, help='Measured iterations per mode')
    parser.add_argument('--frames', type=int, default=3, help='Frame limit per launch')
    parser.add_argument('--width', type=int, default=360, help='Logical surface width')
    parser.add_argument('--height', type=int, default=640, help='Logical surface height')
    parser.add_argument('--timeout', type=float, default=60.0, help='Per-run timeout in seconds')
    parser.add_argument(
        '--headless',
        action='store_true',
        help='Force SDL dummy video driver and software renderer/canvas',
    )
    parser.add_argument('--output', type=Path, help='Optional JSON report output path')
    args = parser.parse_args(argv)
    if args.runs < 1:
        parser.error('--runs must be at least 1')
    if args.frames < 1 or args.frames > 600:
        parser.error('--frames must be between 1 and 600')
    if args.width < 1 or args.height < 1:
        parser.error('--width and --height must be positive')
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error('--timeout must be finite and positive')
    if (
        args.output
        and args.apk.exists()
        and args.output.exists()
        and args.output.samefile(args.apk)
    ):
        parser.error('--output would overwrite the APK')
    return args


def _build_runtime_env(
    *, base_env: Dict[str, str], headless: bool, has_native_abis: bool
) -> Dict[str, str]:
    env = dict(base_env)
    env['SHIRAZ_TRACE_FRAMES'] = '1'
    if headless:
        env['SHIRAZ_HOST_SDL_VIDEODRIVER'] = env['SDL_VIDEODRIVER'] = 'dummy'
        env['SHIRAZ_HOST_SDL_RENDER_DRIVER'] = env['SDL_RENDER_DRIVER'] = 'software'
        env['SHIRAZ_RENDERER'] = 'software'
        env['SHIRAZ_CANVAS'] = 'software'
        if has_native_abis:
            env['SHIRAZ_GUEST_LOADER'] = '1'
    else:
        env['SHIRAZ_GUEST_LOADER'] = '1'
        env['SHIRAZ_EGL_ZERO_COPY'] = 'require'
        env['SHIRAZ_RENDERER'] = 'gpu'
        env['SHIRAZ_CANVAS'] = 'gpu'
        env['SDL_RENDER_DRIVER'] = 'opengles2'
    return env


def _extract_field(line: str, prefix: str) -> Optional[str]:
    for token in line.split():
        if token.startswith(prefix):
            return token.split('=', 1)[1]
    return None


def _stream_process(
    proc: subprocess.Popen, read_fd: int, start_time: float, timeout: float
) -> Dict[str, object]:
    """Read merged runtime logs from read_fd until EOF/exit, enforcing timeout."""
    os.set_blocking(read_fd, False)
    selector = selectors.DefaultSelector()
    selector.register(read_fd, selectors.EVENT_READ)
    deadline = start_time + timeout
    pending = ''
    first_frame_ms: Optional[float] = None
    renderer: Optional[str] = None
    canvas: Optional[str] = None
    egl_match: Optional[bool] = None
    timed_out = False
    tail: List[str] = []

    def process_line(line: str, stamp: float) -> None:
        nonlocal first_frame_ms, renderer, canvas, egl_match
        clean = line.strip()
        if clean:
            tail.append(clean)
            if len(tail) > 25:
                del tail[0]
        if first_frame_ms is None and parse_first_frame_marker(clean):
            first_frame_ms = round((stamp - start_time) * 1000.0, 2)
        if 'SHIRAZ_PRESENTATION ' in clean:
            renderer = _extract_field(clean, 'renderer=') or renderer
        elif 'SHIRAZ_CANVAS ' in clean:
            canvas = _extract_field(clean, 'backend=') or canvas
        elif 'SHIRAZ_EGL_SURFACE ' in clean:
            match_val = _extract_field(clean, 'match=')
            if match_val is not None:
                egl_match = match_val == '1'

    try:
        while selector.get_map():
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                timed_out = True
                break
            events = selector.select(timeout=min(0.1, remaining))
            if not events:
                if proc.poll() is not None:
                    # Drain any remaining bytes on the pipe after child exit.
                    continue
                continue
            now = time.monotonic()
            try:
                chunk = os.read(read_fd, 16384)
            except BlockingIOError:
                continue
            except OSError:
                break
            if not chunk:
                selector.unregister(read_fd)
                break
            pending += chunk.decode('utf-8', errors='replace')
            while '\n' in pending:
                line, pending = pending.split('\n', 1)
                process_line(line, now)
        if pending:
            process_line(pending, time.monotonic())
    finally:
        selector.close()

    if timed_out:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    try:
        exit_code = proc.wait(timeout=5.0)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        exit_code = proc.wait(timeout=5.0)
    exit_ms = round((time.monotonic() - start_time) * 1000.0, 2)

    error: Optional[str] = None
    if timed_out:
        error = f'Timed out after {timeout:.1f}s'
    elif exit_code != 0:
        error = f'Exited with status {exit_code}'
    elif first_frame_ms is None:
        error = 'No SHIRAZ_DRAW_TIMING marker emitted'

    sample: Dict[str, object] = {
        'exit_code': exit_code,
        'first_frame_ms': first_frame_ms,
        'exit_ms': exit_ms,
        'renderer': renderer,
        'canvas': canvas,
        'egl_match': egl_match,
        'error': error,
    }
    if error is not None:
        sample['log_tail'] = tail[-15:]
    return sample


def _run_cli_launch(
    apk: Path,
    args: argparse.Namespace,
    env: Dict[str, str],
) -> Dict[str, object]:
    command = [
        str(CLI),
        'run',
        str(apk),
        '--use-sdk',
        str(args.use_sdk),
        '--frames',
        str(args.frames),
        '--width',
        str(args.width),
        '--height',
        str(args.height),
        '--timeout',
        str(int(math.ceil(args.timeout))),
    ]
    start = time.monotonic()
    proc = subprocess.Popen(
        command,
        cwd=ROOT,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    assert proc.stdout is not None
    try:
        return _stream_process(proc, proc.stdout.fileno(), start, args.timeout)
    finally:
        proc.stdout.close()


def _summarize_mode(samples: Sequence[Dict[str, object]]) -> Dict[str, object]:
    ok = [s for s in samples if s['error'] is None]
    ff_vals = [float(s['first_frame_ms']) for s in ok if s['first_frame_ms'] is not None]
    exit_vals = [float(s['exit_ms']) for s in ok if s['exit_ms'] is not None]
    return {
        'available': True,
        'samples': list(samples),
        'first_frame_summary': summarize_samples(ff_vals),
        'exit_summary': summarize_samples(exit_vals),
        'failures': sum(1 for s in samples if s['error'] is not None),
    }


def _benchmark_warm_pool(apk, args, env, work):
    """Measure show requests through the actual Linux resident window protocol."""
    if platform.system() != 'Linux':
        return dict(_summarize_mode([]), available=False, reason='Resident windows require Linux')
    command = [
        CLI,
        'run',
        apk,
        '--width',
        str(args.width),
        '--height',
        str(args.height),
        '--use-sdk',
        str(args.use_sdk),
        '--warm',
    ]

    def control(action):
        status = subprocess.run(
            [*command, action],
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
            timeout=args.timeout,
            check=True,
        )
        return status.stdout.strip()

    samples = []
    with (work / 'resident.log').open('wb') as log:
        begin = time.monotonic()
        worker = subprocess.Popen(
            [*command, 'prepare'],
            cwd=ROOT,
            env=env,
            stdout=log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        try:
            while control('status') != 'prepared':
                if worker.poll() is not None or time.monotonic() - begin > args.timeout:
                    raise RuntimeError('Resident activity failed to prepare')
                time.sleep(0.03)
            boot = round((time.monotonic() - begin) * 1000, 2)
            for _ in range(args.runs):
                start = time.monotonic()
                if control('open') != 'presented':
                    raise RuntimeError('Missing presentation acknowledgement')
                elapsed = round((time.monotonic() - start) * 1000, 2)
                samples.append(dict(first_frame_ms=elapsed, exit_ms=None, error=None))
                if control('hide') != 'hidden':
                    raise RuntimeError('Unable to hide resident activity')
        finally:
            if worker.poll() is None:
                try:
                    control('stop')
                    worker.wait(timeout=5)
                except subprocess.SubprocessError:
                    if worker.poll() is None:
                        os.killpg(worker.pid, signal.SIGKILL)
                        worker.wait()
    return dict(_summarize_mode(samples), standby_boot_ms=boot, metric='show-to-presented')


def run_benchmark(args: argparse.Namespace) -> Dict[str, object]:
    """Execute the requested startup modes and return the structured report."""
    apk = args.apk.resolve()
    report = inspect_apk(apk)
    manifest = report['manifest']
    package = manifest['package']
    sha256 = report['apk_sha256']
    has_native = bool(report['native_abis'])
    run_env = _build_runtime_env(
        base_env=dict(os.environ), headless=args.headless, has_native_abis=has_native
    )

    bench_root = ROOT / 'build/benchmarks'
    bench_root.mkdir(parents=True, exist_ok=True)
    modes_to_run = ('cold', 'warm', 'warm-pool') if args.mode == 'all' else (args.mode,)
    version = (ROOT / 'VERSION').read_text(encoding='ascii').strip()
    results = {}
    with tempfile.TemporaryDirectory(dir=bench_root) as directory:
        work = Path(directory)
        if 'cold' in modes_to_run:
            cold = []
            for run in range(args.runs):
                env = run_env | stage_runtime(ROOT, work / f'cold-{run}')
                cold.append(_run_cli_launch(apk, args, env))
            results['cold'] = _summarize_mode(cold)
        if 'warm' in modes_to_run:
            env = run_env | stage_runtime(ROOT, work / 'warm')
            _run_cli_launch(apk, args, env)
            results['warm'] = _summarize_mode(
                [_run_cli_launch(apk, args, env) for _ in range(args.runs)]
            )
        if 'warm-pool' in modes_to_run:
            env = run_env | stage_runtime(ROOT, work / 'resident')
            results['warm-pool'] = _benchmark_warm_pool(apk, args, env, work)

    return {
        'host': {
            'system': platform.system(),
            'release': platform.release(),
            'machine': platform.machine(),
            'version': version,
        },
        'apk': {
            'path': str(args.apk),
            'package': package,
            'sha256': sha256,
            'native_abis': report['native_abis'],
        },
        'config': {
            'sdk': args.use_sdk,
            'runs': args.runs,
            'frames': args.frames,
            'width': args.width,
            'height': args.height,
            'timeout': args.timeout,
            'headless': args.headless,
        },
        'modes': results,
    }


def main(argv: Optional[Sequence[str]] = None) -> int:
    args = parse_args(argv)
    payload = run_benchmark(args)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(payload, indent=2) + '\n', encoding='utf-8')
    pkg = payload['apk']['package']
    print(f"STARTUP_BENCHMARK package={pkg} version={payload['host']['version']}")
    for mode_name, mode_data in payload['modes'].items():
        if not mode_data.get('available', True):
            print(f"  {mode_name}: unavailable ({mode_data.get('reason', 'unknown')})")
            continue
        ff = mode_data['first_frame_summary']
        ex = mode_data['exit_summary']
        extra = (
            f" standby_boot_ms={mode_data['standby_boot_ms']}"
            if 'standby_boot_ms' in mode_data
            else ''
        )
        print(
            f"  {mode_name}: ok={ff['count']}/{len(mode_data['samples'])}"
            f" first_frame_ms(min={ff['min_ms']}, med={ff['median_ms']}, p95={ff['p95_ms']})"
            f" exit_ms(med={ex['median_ms']}){extra}"
        )
    return int(any(mode['failures'] for mode in payload['modes'].values()))


if __name__ == '__main__':
    raise SystemExit(main())

# SPDX-License-Identifier: GPL-3.0-only
"""Run the CLI built by this checkout, independent of PATH and the caller's cwd."""

import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
CLI = ROOT / 'build/bin/shiraz-cli'


def output(*args, timeout=180):
    if not CLI.is_file():
        raise RuntimeError(f'Missing {CLI}. Run make cli first.')
    result = subprocess.run(
        [CLI, *args],
        env=dict(os.environ, SHIRAZ_HOME=str(ROOT)),
        capture_output=True,
        timeout=timeout,
        text=True,
    )
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or f'Shiraz exited with {result.returncode}')
    return result.stdout


def inspect_apk(apk):
    return json.loads(output('inspect', apk))


def prepare(apk, architecture, version, runtime_api, native_dir, *, aot, name=None):
    """Select the ABI once. Copy the checked .so files into a fresh staging directory."""
    if output('--version').strip() != f'Shiraz {version}':
        raise RuntimeError(f'Rebuild the CLI for Shiraz {version} with make cli')
    return json.loads(
        output(
            'pkg',
            'prepare',
            '--apk',
            apk,
            '--arch',
            architecture,
            '--version',
            version,
            '--runtime-api',
            str(runtime_api),
            '--digitalis',
            '--native-dir',
            native_dir,
            *(['--aot'] if aot else []),
            *(['--name', name] if name else []),
        )
    )


def write_properties(share, payload):
    for name in ('application', 'launch'):
        (share / f'{name}.properties').write_text(payload[f'{name}_properties'], encoding='utf-8')


def tool(*args, data=None, timeout=180):
    """Call the workspace fixture tool with bytes on stdin and UTF-8 output."""
    exe = ROOT / 'build/bin/shiraz-build'
    if not exe.is_file():
        raise RuntimeError(f'Missing {exe}. Run make build-tools first.')
    result = subprocess.run([exe, *args], input=data, capture_output=True, timeout=timeout)
    if result.returncode:
        raise RuntimeError(result.stderr.decode(errors='replace').strip())
    return result.stdout.decode()


def flatpak(action, architecture, **options):
    """Delegate Flatpak metadata, runtime compression and bundle writes to Rust."""
    args = ['flatpak', action, '--arch', architecture]
    for key, value in options.items():
        if value is None or value is False:
            continue
        name = '--' + key.replace('_', '-')
        args.append(name)
        if value is not True:
            args.append(str(value))
    return json.loads(tool(*args, timeout=900))


def probe(**spec):
    data = json.dumps(dict(spec, root=ROOT), default=str).encode()
    return json.loads(tool('probe', data=data))


def run_fixture(apk, component, frames, snapshot):
    """Select a declared test activity through the same parser as an interactive launch."""
    result = subprocess.run(
        [
            CLI,
            'run',
            apk,
            '--activity',
            component,
            '--use-sdk',
            '27',
            '--width',
            '96',
            '--height',
            '160',
            '--frames',
            str(frames),
            '--timeout',
            '30',
            '--snapshot',
            snapshot,
        ],
        cwd=ROOT,
        timeout=45,
        capture_output=True,
        text=True,
    )
    if result.returncode:
        raise RuntimeError(result.stderr)
    for line in result.stderr.splitlines():
        if line.startswith('Logs: '):
            return Path(line.removeprefix('Logs: '))
    raise RuntimeError('No launch log directory reported')

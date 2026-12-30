# SPDX-License-Identifier: GPL-3.0-only
"""Validate native runtime inputs before staging a Linux desktop or browser build."""

from pathlib import Path
import struct


def elf(path):
    try:
        with path.open('rb') as f:
            return f.read(4) == b'\x7fELF'
    except OSError:
        return False


def require_architecture(path, architecture):
    expected = {'x86_64': 62, 'aarch64': 183}[architecture]
    with Path(path).open('rb') as source:
        header = source.read(64)
    if (
        len(header) < 64
        or header[:6] != b'\x7fELF\x02\x01'
        or struct.unpack_from('<H', header, 18)[0] != expected
    ):
        raise RuntimeError('Package ELF architecture mismatch: ' + str(path))


def require_rust_launcher(path: Path, architecture: str, version: str) -> bytes:
    """Validate the build ID without running a binary from a template."""
    require_architecture(path, architecture)
    marker = f'Shiraz Rust AppImage launcher {version}\n'.encode('ascii')
    with path.open('rb') as stream:
        contents = stream.read((64 << 20) + 1)
    if len(contents) > 64 << 20 or marker not in contents:
        raise RuntimeError(f'Rebuild the Rust AppImage launcher for Shiraz {version}')
    return contents

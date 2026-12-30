# SPDX-License-Identifier: GPL-3.0-only
"""Collect Rust license texts for a Linux standalone release, entirely offline."""

import hashlib
import os
import platform
from pathlib import Path, PurePosixPath
import subprocess
import tarfile
import tomllib

LICENSE_NAMES = ('LICENSE', 'LICENCE', 'COPYING', 'COPYRIGHT', 'UNLICENSE', 'NOTICE')
REGISTRY = 'registry+https://github.com/rust-lang/crates.io-index'


# The str0m workspace publishes the MIT notice only in its root crate.
# Verified against LICENSE-MIT.txt at both upstream revisions 6b996d99
# and 5f2183ce. Review the notice again on dependency updates.
WORKSPACE_NOTICES = {
    'is-0.12.1': 'str0m-0.26.0',
    'str0m-proto-0.8.0': 'str0m-0.26.0',
    'str0m-rust-crypto-0.7.0': 'str0m-0.26.0',
}


def license_texts(archive, package, checksum, *, workspace_texts=None):
    """Use only the texts in the exact source archive pinned by Cargo.lock."""
    with archive.open('rb') as source:
        if hashlib.file_digest(source, 'sha256').hexdigest() != checksum:
            raise RuntimeError(f'Unexpected source archive checksum for {package}')
        source.seek(0)
        texts = {}
        with tarfile.open(fileobj=source, mode='r:gz') as tar:
            for entry in tar:
                path = PurePosixPath(entry.name)
                if not entry.isfile() or not path.is_relative_to(package) or '..' in path.parts:
                    continue
                if not (
                    path.name.upper().startswith(LICENSE_NAMES)
                    or path.parent.name.upper() == 'LICENSES'
                ):
                    continue
                if not 0 < entry.size <= 1024**2:
                    raise RuntimeError(f'Invalid notice size in {package}')
                texts[str(path.relative_to(package))] = (
                    tar.extractfile(entry).read().decode('utf-8')
                )
    if not texts and workspace_texts is not None:
        return workspace_texts
    if not texts:
        raise RuntimeError(f'No license texts found in {package}')
    return texts


def rust_notices(manifest, programs, dest, *, target=None):
    """Only include registry dependencies of the binaries in this target."""
    cmd = [
        os.environ.get('CARGO', 'cargo'),
        'tree',
        '--locked',
        '--offline',
        '--manifest-path',
        str(manifest),
        '--target',
        target or f'{platform.machine()}-unknown-linux-musl',
        '--edges',
        'normal',
        '--prefix',
        'none',
        '--format',
        '{p}',
    ]
    for program in programs:
        cmd.extend(['-p', program])
    graph = subprocess.check_output(cmd, text=True)
    used = {tuple(line.split()[:2]) for line in graph.splitlines()}
    lock = tomllib.loads(manifest.with_name('Cargo.lock').read_text())
    cache = Path(os.environ.get('CARGO_HOME', Path.home() / '.cargo')) / 'registry/cache'
    records = []
    locked = {f"{p['name']}-{p['version']}": p for p in lock['package']}

    def notices(package):
        item = locked[package]
        if item['source'] != REGISTRY:
            raise RuntimeError(f'Unsupported source for {package}')
        archive = next(cache.glob(f'index.crates.io-*/{package}.crate'), None)
        if archive is None:
            raise RuntimeError(f'Missing cached {package}.crate for release notices')
        parent = WORKSPACE_NOTICES.get(package)
        return license_texts(
            archive, package, item['checksum'], workspace_texts=notices(parent) if parent else None
        )

    for package, item in locked.items():
        name, version = item['name'], item['version']
        if (name, 'v' + version) not in used or 'source' not in item:
            continue
        texts = notices(package)
        records.append(f'{package}\nhttps://crates.io/crates/{name}/{version}\n')
        for path, body in sorted(texts.items()):
            records.append(f'--- {package}/{path} ---\n{body}\n')
    if not records:
        raise RuntimeError('No Rust dependencies found for the standalone release')
    dest.write_text('\n'.join(records), encoding='utf-8')


if __name__ == '__main__':
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', type=Path, default=Path('rust/Cargo.toml'))
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('program', nargs='+')
    options = parser.parse_args()
    options.output.parent.mkdir(parents=True, exist_ok=True)
    rust_notices(options.manifest, options.program, options.output)

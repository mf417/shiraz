#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Package the built browser assembler (AppImage & Flatpak bases) for Pages and GitHub Releases."""

import json
from pathlib import Path
import shutil
import struct
import sys
from zipfile import ZIP_DEFLATED, ZipFile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_appimage import sha256  # noqa: E402
from shiraz_build.elf import require_architecture  # noqa: E402
from make_macos_browser_base import MacBrowserBaseError, verify_macos_browser_base  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
MAX_PAGES_SITE_BYTES = 850 * 1024 * 1024  # Leave safety margin under GitHub Pages' 1 GB limit.


def verify_appimage_base(path, architecture, version):
    """Match the Rust payload assembler's base trailer before publishing a URL."""
    require_architecture(path, architecture)
    marker = f'\x00SHIRAZ-RUST-BASE-1 {architecture} {version}\n'.encode('ascii')
    with path.open('rb') as base:
        if path.stat().st_size >= len(marker):
            base.seek(-len(marker), 2)
            if base.read() == marker:
                return
    raise RuntimeError(f'Missing matching Rust AppImage launcher marker in {path.name}')


class UnmarkedFlatpakBase(RuntimeError):
    """A published base that predates Rust launcher identification."""


def verify_flatpak_base(path: Path, expected_arch: str, expected_version: str) -> None:
    with path.open('rb') as base:
        head = base.read(16)
        if len(head) != 16 or head[:8] != b'SHIRAZFP':
            raise RuntimeError(f'Invalid Flatpak base header in {path.name}')
        version, length = struct.unpack_from('<II', head, 8)
        if version != 1 or not 0 < length <= 16 * 1024 * 1024 or 16 + length >= path.stat().st_size:
            raise RuntimeError(f'Corrupt Flatpak base index in {path.name}')
        index = json.loads(base.read(length))
    if not isinstance(index, dict) or index.get('architecture') != expected_arch:
        raise RuntimeError(f'Flatpak architecture mismatch in {path.name}')
    if index.get('version') != expected_version:
        raise RuntimeError(f'Rust Flatpak launcher version mismatch in {path.name}')
    if 'launcher' not in index:
        raise UnmarkedFlatpakBase(f'Missing Rust Flatpak launcher marker in {path.name}')
    if index['launcher'] != 'shiraz-appimage-run':
        raise RuntimeError(f'Unsupported Flatpak launcher in {path.name}')


def main():
    version = (ROOT / 'VERSION').read_text().strip()
    web = ROOT / 'landing/offline'
    sources = {
        'index.html': web / 'index.html',
        'shiraz-assemble.wasm': ROOT / 'build/builder/shiraz-assemble.wasm',
        'shiraz-builder.mjs': ROOT / 'landing/src/lib/shiraz-builder.mjs',
        'fonts/Manrope-wght.ttf': web / 'fonts/Manrope-wght.ttf',
        'fonts/OFL.txt': web / 'fonts/OFL.txt',
        'fonts/README.md': web / 'fonts/README.md',
    }
    site = ROOT / 'build/pages-site'
    if site.exists():
        shutil.rmtree(site)
    frontend = ROOT / 'landing/build'
    if not (frontend / 'index.html').is_file():
        raise RuntimeError('Build the SvelteKit frontend first: make landing-build')
    shutil.copytree(frontend, site)
    for name, source in sources.items():
        if name == 'index.html':
            continue  # Pages uses SvelteKit; the offline ZIP retains the standalone builder.
        target = site / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
    (site / '.nojekyll').touch()
    (site / 'base').mkdir()
    bases = {}

    for architecture in ('x86_64', 'aarch64'):
        name = f'Shiraz-Browser-Base-{version}-{architecture}.AppImage'
        base = ROOT / 'dist' / name
        digest, named = base.with_suffix('.AppImage.sha256').read_text().strip().split(None, 1)
        if named != name or sha256(base) != digest:
            raise RuntimeError('browser base checksum mismatch: ' + architecture)
        verify_appimage_base(base, architecture, version)
        location = 'base/' + name
        shutil.copy2(base, site / location)
        appimage_entry = dict(base_file=location, base_sha256=digest, base_size=base.stat().st_size)
        formats = {'appimage': appimage_entry}

        fp_name = f'Shiraz-Flatpak-Base-{version}-{architecture}.flatpak-base'
        fp_base = ROOT / 'dist' / fp_name
        if fp_base.is_file():
            fp_digest, fp_named = (
                fp_base.with_suffix('.flatpak-base.sha256').read_text().strip().split(None, 1)
            )
            if fp_named != fp_name or sha256(fp_base) != fp_digest:
                raise RuntimeError('Flatpak base checksum mismatch: ' + architecture)
            verify_flatpak_base(fp_base, architecture, version)
            fp_location = 'base/' + fp_name
            shutil.copy2(fp_base, site / fp_location)
            formats['flatpak'] = dict(
                base_file=fp_location, base_sha256=fp_digest, base_size=fp_base.stat().st_size
            )

        if architecture == 'aarch64':
            mac_name = f'Shiraz-macOS-Base-{version}-arm64.zip'
            mac_base = ROOT / 'dist' / mac_name
            if mac_base.is_file():
                mac_sha_path = Path(f'{mac_base}.sha256')
                mac_digest, mac_named = mac_sha_path.read_text().strip().split(None, 1)
                if mac_named != mac_name or sha256(mac_base) != mac_digest:
                    raise MacBrowserBaseError('macOS base checksum mismatch: ' + mac_name)
                verify_macos_browser_base(mac_base)
                mac_location = 'base/' + mac_name
                shutil.copy2(mac_base, site / mac_location)
                formats['macos'] = dict(
                    base_file=mac_location,
                    base_sha256=mac_digest,
                    base_size=mac_base.stat().st_size,
                )

        bases[architecture] = {**appimage_entry, 'formats': formats}

    browser_runtime = None
    from make_browser_runtime import verify_unkernel_erofs

    for ext, fmt in (('.erofs', 'erofs'), ('.img', 'ext4')):
        rt_name = f'Shiraz-Browser-Runtime-{version}-aarch64{ext}'
        rt_path = ROOT / 'dist' / rt_name
        if rt_path.is_file():
            rt_sha_file = Path(str(rt_path) + '.sha256')
            rt_digest, rt_named = rt_sha_file.read_text().strip().split(None, 1)
            if rt_named != rt_name or sha256(rt_path) != rt_digest:
                raise RuntimeError('browser runtime checksum mismatch: ' + rt_name)
            if fmt == 'erofs':
                verify_unkernel_erofs(rt_path)
            rt_location = 'base/' + rt_name
            shutil.copy2(rt_path, site / rt_location)
            browser_runtime = dict(
                file=rt_location,
                sha256=rt_digest,
                size=rt_path.stat().st_size,
                format=fmt,
                architecture='aarch64',
                features=['fb0', 'aot'],
            )
            break

    manifest = {
        'version': version,
        'architectures': bases,
        'base_file': bases['x86_64']['base_file'],
        'base_sha256': bases['x86_64']['base_sha256'],
        'base_size': bases['x86_64']['base_size'],
        'release_url': f'https://github.com/spectre-oss/shiraz/releases/tag/v{version}',
    }
    if browser_runtime is not None:
        manifest['browser_runtime'] = browser_runtime
    (site / 'release.json').write_text(json.dumps(manifest, indent=2) + '\n')

    total_site_bytes = sum(p.stat().st_size for p in site.rglob('*') if p.is_file())
    if total_site_bytes > MAX_PAGES_SITE_BYTES:
        raise RuntimeError(
            f'Pages site ({total_site_bytes} bytes) exceeds budget ({MAX_PAGES_SITE_BYTES} bytes)'
        )

    bundle = ROOT / 'dist' / f'Shiraz-Browser-Builder-{version}.zip'
    with ZipFile(bundle, 'w', ZIP_DEFLATED, compresslevel=9) as archive:
        for name, source in sources.items():
            archive.write(source, name)
    print(f'PAGES_SITE_READY {site} ({total_site_bytes} bytes)')
    print(f'BUILDER_RELEASE_READY {bundle}')


if __name__ == '__main__':
    main()

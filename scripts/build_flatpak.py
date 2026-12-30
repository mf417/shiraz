#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Build a sandboxed single-file Flatpak bundle (.flatpak) from an architecture-matched APK."""

import argparse
import fcntl
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))

from build_appimage import (  # noqa: E402
    DOWNLOADS,
    RUNTIME_LIBS,
    Libraries,
    bundle_digitalis,
    copy_file,
    fetch,
    framework_builder,
    notices,
    package_bionic_libc,
    remove_staging_tree,
    resolve_digitalis_dir,
    sha256,
    validate_bundle_architectures,
    validate_unwind_abi,
)
from package_aot import compile_package  # noqa: E402
from package_desktop import package_desktop  # noqa: E402

from shiraz_build.cli import flatpak, prepare, write_properties  # noqa: E402
from shiraz_build.elf import elf, require_rust_launcher  # noqa: E402
from shiraz_build.layout import HOST, JARS  # noqa: E402

# Core C/C++, GL/DRM, Wayland/X11, and audio protocol SONAMEs supplied by
# org.freedesktop.Platform//24.08 so hardware GPU/Mesa/DMA-BUF and host audio
# work directly inside Flatpak without duplicating or conflicting with glibc.
PLATFORM_PROVIDED_LIBS = frozenset(
    {
        'ld-linux-x86-64.so.2',
        'ld-linux-aarch64.so.1',
        'libc.so.6',
        'libm.so.6',
        'libdl.so.2',
        'libpthread.so.0',
        'librt.so.1',
        'libresolv.so.2',
        'libutil.so.1',
        'libnss_dns.so.2',
        'libnss_files.so.2',
        'libanl.so.1',
        'libmvec.so.1',
        'libgcc_s.so.1',
        'libstdc++.so.6',
        'libGL.so.1',
        'libGLX.so.0',
        'libGLdispatch.so.0',
        'libEGL.so.1',
        'libEGL_mesa.so.0',
        'libGLESv2.so.2',
        'libgbm.so.1',
        'libdrm.so.2',
        'libglapi.so.0',
        'libwayland-client.so.0',
        'libwayland-egl.so.1',
        'libwayland-cursor.so.0',
        'libwayland-server.so.0',
        'libxkbcommon.so.0',
        'libX11.so.6',
        'libX11-xcb.so.1',
        'libxcb.so.1',
        'libXext.so.6',
        'libXcursor.so.1',
        'libXi.so.6',
        'libXfixes.so.3',
        'libXrandr.so.2',
        'libXrender.so.1',
        'libasound.so.2',
        'libpulse.so.0',
        'libpulse-simple.so.0',
        'libpipewire-0.3.so.0',
        'libdbus-1.so.3',
    }
)


def _write_dex2oat_wrapper(path: Path, architecture: str) -> None:
    if architecture == 'aarch64':
        loader = 'ld-linux-aarch64.so.1'
        multiarch = 'aarch64-linux-gnu'
        sysloader = '/lib/ld-linux-aarch64.so.1'
    else:
        loader = 'ld-linux-x86-64.so.2'
        multiarch = 'x86_64-linux-gnu'
        sysloader = '/lib64/ld-linux-x86-64.so.2'
    path.write_text(
        '#!/bin/sh\n'
        'base=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd) || exit 1\n'
        f'if [ -f "$base/lib/{loader}" ]; then\n'
        f'    exec "$base/lib/{loader}" --library-path "$base/lib" "$base/art/bin/dex2oat" "$@"\n'
        'fi\n'
        f'exec "{sysloader}" --library-path "$base/lib:/usr/lib/{multiarch}:/lib/{multiarch}" "$base/art/bin/dex2oat" "$@"\n',
        encoding='utf-8',
    )
    path.chmod(0o755)


def build(args):
    with tempfile.TemporaryDirectory(dir=ROOT / 'build') as scratch:
        return _build(args, Path(scratch) / 'android-lib')


def _build(args, native_dir):
    patchelf = shutil.which('patchelf') or ROOT / '.local/bin/patchelf'
    if not Path(patchelf).is_file():
        raise RuntimeError('Packaging requires patchelf; run make packaging-tools')
    architecture = platform.machine()
    if architecture not in ('x86_64', 'aarch64'):
        raise RuntimeError('Flatpak packaging supports Linux x86_64 and aarch64 only')
    multiarch = 'aarch64-linux-gnu' if architecture == 'aarch64' else 'x86_64-linux-gnu'
    apk = args.apk.resolve()
    version = (ROOT / 'VERSION').read_text().strip()
    sdk_tool, runtime_api = framework_builder(architecture, version)
    report = prepare(
        apk, architecture, version, runtime_api, native_dir, aot=not args.no_aot, name=args.name
    )
    digitalis_requested = bool(
        getattr(args, 'digitalis', False) or getattr(args, 'digitalis_dir', None)
    )
    use_digitalis = report['digitalis']
    digitalis_dir = None
    if use_digitalis:
        digitalis_dir = resolve_digitalis_dir(
            getattr(args, 'digitalis_dir', None), required=digitalis_requested
        )
        if digitalis_dir is None:
            raise RuntimeError(
                'APK has only arm64-v8a native libraries on x86_64; build Digitalis with '
                '`make runtime-digitalis` and pass --digitalis'
            )
    elif digitalis_requested:
        digitalis_dir = resolve_digitalis_dir(getattr(args, 'digitalis_dir', None), required=True)
    package = report['package']
    title = report['title']
    layout = flatpak(
        'layout',
        architecture,
        package=package,
        title=title,
        app_id=args.app_id,
        no_network=args.no_internet,
        runtime_branch=args.runtime_branch,
        runtime_repo=args.runtime_repo,
    )
    app_id = layout['app_id']
    slug = re.sub(r'[^A-Za-z0-9._-]+', '-', title).strip('-.') or 'App'

    work = args.work_dir.resolve() if args.work_dir else ROOT / 'build/flatpak'
    work.mkdir(parents=True, exist_ok=True)
    lock = (work / '.lock').open('a')
    fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    cache = ROOT / '.deps/appimage-tools' / architecture
    cache.mkdir(parents=True, exist_ok=True)
    ca = fetch('mozilla-ca.pem', cache, architecture)

    stage = work / (app_id + '.stage')
    if stage.exists():
        remove_staging_tree(stage)
    files_dir = stage / 'files'
    share = files_dir / 'usr/share/shiraz'
    share.mkdir(parents=True)
    binaries = files_dir / 'usr/bin'
    binaries.mkdir(parents=True)
    app_bin = files_dir / 'bin'
    app_bin.mkdir(parents=True)

    launcher = ROOT / 'build/shiraz-appimage-run'
    require_rust_launcher(launcher, architecture, version)
    copy_file(launcher, binaries / 'shiraz-app')
    copy_file(ROOT / 'packaging/shiraz-flatpak-run', app_bin / 'shiraz-flatpak-run')
    (app_bin / 'shiraz-flatpak-run').chmod(0o755)

    libraries = Libraries(files_dir)
    unwind_override = os.environ.get('SHIRAZ_LIBUNWIND_SO8')
    if unwind_override:
        library_path = libraries.env['LD_LIBRARY_PATH']
        try:
            libraries.env['LD_LIBRARY_PATH'] = library_path + ':/usr/lib/' + multiarch
            libraries.add(Path(unwind_override), 'libunwind.so.8')
        finally:
            libraries.env['LD_LIBRARY_PATH'] = library_path
    libraries.scan(binaries / 'shiraz-app')
    for name in RUNTIME_LIBS:
        libraries.add(ROOT / 'build' / ('lib' + name + '.so'))
    if (ROOT / 'build/libaaudio.so').is_file():
        libraries.add(ROOT / 'build/libaaudio.so')
    if (ROOT / 'build/libvulkan.so').is_file():
        libraries.add(ROOT / 'build/libvulkan.so')
    libraries.add(ROOT / 'build/libOpenSLES.so.1')
    libraries.add(ROOT / 'build/libOpenSLES.so.1', 'libOpenSLES.so')
    if (ROOT / 'build/libshiraz-video.so').is_file():
        copy_file(ROOT / 'build/libshiraz-video.so', files_dir / 'usr/lib/libshiraz-video.so')
    for folder in (HOST / 'lib64', ROOT / '.local/lib'):
        for path in sorted(folder.glob('*.so*')):
            if elf(path):
                libraries.add(path)
    validate_unwind_abi(libraries.directory)

    for name in ('dalvikvm', 'dex2oat'):
        source = HOST / 'bin' / name
        if name == 'dalvikvm' and (HOST / 'bin/dalvikvm64').is_file():
            source = HOST / 'bin/dalvikvm64'
        copy_file(source, files_dir / 'usr/art/bin' / name)
        libraries.scan(source)
    (files_dir / 'usr/art/lib64').symlink_to('../lib')
    for name in JARS:
        copy_file(HOST / 'framework' / name, files_dir / 'usr/art/framework' / name)
    _write_dex2oat_wrapper(binaries / 'dex2oat', architecture)

    subprocess.run(
        [sdk_tool, ROOT / 'build/shiraz-framework.jar', share / 'shiraz-framework.jar'],
        check=True,
        timeout=120,
    )
    for source, name in [
        (apk, 'original.apk'),
        (ROOT / 'build/framework-res/framework-res.apk', 'framework-res.apk'),
        (ROOT / 'VERSION', 'VERSION'),
    ]:
        copy_file(source, share / name)
    if sha256(share / 'original.apk') != report['apk_sha256']:
        raise RuntimeError('Input APK changed while packaging')
    for source, name in [
        (ROOT / '.local/share/shiraz/fonts', 'fonts'),
        (ROOT / '.local/share/espeak-ng-data', 'espeak-ng-data'),
    ]:
        shutil.copytree(source, share / name, symlinks=False)
    copy_file(ROOT / 'packaging/android-fonts.xml', share / 'fonts/android-fonts.xml')
    shutil.move(native_dir, files_dir / 'usr/android-lib')
    native_payload = report['native_payload']
    digitalis_meta = (
        bundle_digitalis(files_dir, libraries, digitalis_dir) if use_digitalis else None
    )
    copy_file(
        ROOT / '.local/share/bionic_translation/cfg.d/bionic_translation.cfg',
        share / 'bionic_translation/cfg.d/bionic_translation.cfg',
    )
    cfg = share / 'bionic_translation/cfg.d/bionic_translation.cfg'
    cfg_text = cfg.read_text()
    for android_name, host_name in (
        ('libEGL.so', 'libEGL.so.1'),
        ('libGLESv2.so', 'libGLESv2.so.2'),
        ('libGLESv3.so', 'libGLESv2.so.2'),
    ):
        cfg_text = re.sub(
            r'^' + re.escape(android_name) + r'\s+' + re.escape(host_name) + r'\b',
            android_name + ' libEGL_shiraz.so.1',
            cfg_text,
            flags=re.M,
        )
    cfg.write_text(cfg_text)
    copy_file(
        ROOT / 'packaging/bionic-host.cfg', share / 'bionic_translation/cfg.d/shiraz-host.cfg'
    )
    (files_dir / 'usr/lib/libandroid.so.0').symlink_to('libandroid.so')
    (share / 'fonts.conf').write_text(
        '<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">'
        '<fontconfig><dir prefix="relative">fonts</dir><cachedir prefix="xdg">fontconfig</cachedir>'
        '<alias><family>sans-serif</family><prefer><family>Noto Sans</family></prefer></alias>'
        '<alias><family>serif</family><prefer><family>Noto Serif</family></prefer></alias>'
        '<alias><family>monospace</family><prefer><family>Droid Sans Mono</family></prefer></alias>'
        '</fontconfig>\n'
    )

    classes = work / 'trust-classes'
    classes.mkdir(exist_ok=True)
    subprocess.run(
        ['javac', '-d', str(classes), str(ROOT / 'packaging/BuildTrustStore.java')], check=True
    )
    subprocess.run(
        ['java', '-cp', str(classes), 'BuildTrustStore', str(ca), str(share / 'cacerts.jks')],
        check=True,
    )

    aot = (
        None
        if args.no_aot
        else compile_package(files_dir, work / 'aot-logs', HOST, JARS, ROOT / '.local')
    )
    write_properties(share, report)
    # Always ship our EGL shim for Android guest libraries; Platform supplies host libEGL.so.1.
    shim = files_dir / 'usr/lib/libEGL_shiraz.so.1'
    copy_file(ROOT / 'build/libEGL_shim.so', shim)
    libraries.extra_sources['usr/lib/libEGL_shiraz.so.1'] = {
        'source': 'build/libEGL_shim.so',
        'sha256': sha256(shim),
    }

    package_bionic_libc(libraries)

    # Remove core libs supplied by org.freedesktop.Platform//24.08 unless --bundle-system-libs.
    if not args.bundle_system_libs:
        for soname in PLATFORM_PROVIDED_LIBS:
            candidate = libraries.directory / soname
            if candidate.exists() or candidate.is_symlink():
                candidate.unlink()
                libraries.sources.pop(soname, None)

    notices(share, libraries)

    # Render desktop icon via BuildDesktopIcon into a temporary folder, then export into Flatpak paths.
    with tempfile.TemporaryDirectory(prefix='shiraz-flatpak-icon-', dir=work) as icon_tmp:
        icon_dir = Path(icon_tmp)
        package_desktop(apk, icon_dir, title)
        rendered_icon = icon_dir / 'shiraz-icon.png'
        for root_prefix in (files_dir / 'share', stage / 'export/share'):
            apps_dir = root_prefix / 'applications'
            icons_dir = root_prefix / 'icons/hicolor/256x256/apps'
            meta_dir = root_prefix / 'metainfo'
            apps_dir.mkdir(parents=True, exist_ok=True)
            icons_dir.mkdir(parents=True, exist_ok=True)
            meta_dir.mkdir(parents=True, exist_ok=True)
            (apps_dir / f'{app_id}.desktop').write_text(layout['desktop'], encoding='utf-8')
            copy_file(rendered_icon, icons_dir / f'{app_id}.png')
            (meta_dir / f'{app_id}.metainfo.xml').write_text(layout['metainfo'], encoding='utf-8')

    (stage / 'metadata').write_text(layout['metadata'], encoding='utf-8')

    provenance = {
        'format': 'Shiraz Flatpak v1',
        'launcher': 'shiraz-appimage-run',
        'runtime_api': runtime_api,
        'app_id': app_id,
        'runtime': f"org.freedesktop.Platform/{architecture}/{layout['runtime_branch']}",
        'runtime_repo': layout['runtime_repo'],
        'allow_network': not args.no_internet,
        'version': version,
        'apk_sha256': report['apk_sha256'],
        'package': package,
        'apk_version': report['apk_version'],
        'architecture': architecture,
        'native_payload': native_payload,
        'digitalis': digitalis_meta,
        'libraries': libraries.sources,
        'public_assets': libraries.extra_sources,
        'aot': aot,
        'tools': {
            'mozilla-ca.pem': {
                'url': DOWNLOADS['mozilla-ca.pem'][0],
                'sha256': DOWNLOADS['mozilla-ca.pem'][1],
            }
        },
        'execution': (
            'standalone ART with packaged boot image and speed-filter AOT plus JIT inside Flatpak; unchanged APK'
            if aot
            else 'standalone ART with JIT inside Flatpak; unchanged APK; no AOT'
        ),
        'compatibility': 'Packaging does not resolve outstanding Android API compatibility failures.',
    }
    (share / 'bundle.json').write_text(json.dumps(provenance, indent=2) + '\n')

    validate_bundle_architectures(files_dir, architecture, digitalis_enabled=use_digitalis)
    for binary in files_dir.rglob('*'):
        if binary.is_file() and not binary.is_symlink() and elf(binary):
            if binary.suffix not in ('.oat', '.odex') and not binary.is_relative_to(
                files_dir / 'usr/android-lib'
            ):
                binary.chmod(binary.stat().st_mode | 0o200)
                subprocess.run([str(patchelf), '--remove-rpath', str(binary)], check=True)
                subprocess.run(['strip', '--strip-unneeded', str(binary)], check=True)

    hashes = {
        str(p.relative_to(files_dir)): sha256(p)
        for p in sorted(files_dir.rglob('*'))
        if p.is_file()
    }
    (share / 'files.sha256.json').write_text(json.dumps(hashes, indent=2) + '\n')

    output = (
        args.output.resolve()
        if args.output
        else ROOT / 'dist' / f'{slug}-Shiraz-{version}-{architecture}.flatpak'
    )
    if not output.is_relative_to((ROOT / 'dist').resolve()) or output.suffix != '.flatpak':
        raise RuntimeError('Flatpak outputs must be under dist/ and end in .flatpak')
    output.parent.mkdir(parents=True, exist_ok=True)
    flatpak(
        'bundle',
        architecture,
        stage=stage,
        app_id=app_id,
        runtime_repo=layout['runtime_repo'],
        output=output,
    )
    output.with_suffix('.flatpak.sha256').write_text(sha256(output) + '  ' + output.name + '\n')
    print('FLATPAK_READY ' + str(output))
    print('FLATPAK_APP_ID ' + app_id)
    print('FLATPAK_STAGE_READY ' + str(stage))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--apk', type=Path, required=True)
    parser.add_argument('--output', type=Path)
    parser.add_argument(
        '--work-dir',
        type=Path,
        help='Override temporary staging directory (default: build/flatpak)',
    )
    parser.add_argument('--name', help='Display name; defaults to the last package segment')
    parser.add_argument('--app-id', help='Explicit reverse-DNS Flatpak App ID override')
    parser.add_argument('--runtime-branch')
    parser.add_argument('--runtime-repo')
    parser.add_argument(
        '--no-aot', action='store_true', help='Build a smaller JIT-only Flatpak without AOT'
    )
    parser.add_argument(
        '--no-internet', action='store_true', help='Omit network sharing from Flatpak sandbox'
    )
    parser.add_argument(
        '--bundle-system-libs',
        action='store_true',
        help='Keep host glibc/Mesa/display libs inside /app/usr/lib instead of using org.freedesktop.Platform libs',
    )
    parser.add_argument(
        '--digitalis',
        action='store_true',
        help='Bundle the Digitalis ARM64-on-x86_64 native bridge for arm64-v8a APKs on x86_64',
    )
    parser.add_argument(
        '--digitalis-dir',
        type=Path,
        help='Directory containing built Digitalis libraries (libberberis_arm64.so + proxies)',
    )
    args = parser.parse_args()
    try:
        build(args)
    except (OSError, RuntimeError, subprocess.CalledProcessError) as error:
        raise SystemExit('Flatpak build failed: ' + str(error))


if __name__ == '__main__':
    main()

# SPDX-License-Identifier: GPL-3.0-only
"""Isolated source-tree views for benchmarks. Never move a user's data or logs."""

from pathlib import Path


def stage_runtime(source, root, *, framework=None, native=None):
    """Provide required runtime inputs by reference and keep transient output local."""
    root, source = Path(root), Path(source).resolve()
    build = root / 'build'
    build.mkdir(parents=True)
    for name in ('VERSION', 'context', '.local', '.deps', 'packaging'):
        path = source / name
        if path.exists():
            (root / name).symlink_to(path, target_is_directory=path.is_dir())
    for path in (source / 'build').iterdir():
        if path.name in ('framework-res', 'macos', 'digitalis-host'):
            (build / path.name).symlink_to(path, target_is_directory=True)
        elif path.is_file() and ('.so' in path.suffixes or path.suffix == '.jar'):
            target = path
            if framework and path.name == 'shiraz-framework.jar':
                target = framework.resolve(strict=True)
            elif native and '.so' in path.suffixes and (native / path.name).is_file():
                target = (native / path.name).resolve(strict=True)
            (build / path.name).symlink_to(target)
    # The Rust CLI reads launch metadata, managed SDK code and native APK
    # libraries from XDG_CACHE_HOME independently of the app data directory.
    cache = root / 'cache'
    cache.mkdir(mode=0o700)
    return {
        'SHIRAZ_HOME': str(root),
        'SHIRAZ_DATA_ROOT': str(root),
        'XDG_CACHE_HOME': str(cache),
    }

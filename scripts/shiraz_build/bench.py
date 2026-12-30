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
    return {'SHIRAZ_HOME': str(root), 'SHIRAZ_DATA_ROOT': str(root)}

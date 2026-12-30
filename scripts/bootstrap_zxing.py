#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Prepare pinned ZXing Java sources for offline Vision, at framework build time only."""

import io
import re
import zipfile
from pathlib import Path
from urllib.error import HTTPError

from pinned_source import source_bytes

ROOT = Path(__file__).resolve().parents[1]
NAME = "core-3.6.0-sources.jar"
CACHE = ROOT / ".deps/zxing" / NAME
SHA256 = "13ecdbc27cd2477f3f9d6eb99b9342c20b8fd4cc2a33be39af64b2004814b178"
ARTIFACT = "/maven2/com/google/zxing/core/3.6.0/" + NAME
SOURCE = "https://repo.maven.apache.org" + ARTIFACT
MIRROR = "https://maven-central.storage-download.googleapis.com" + ARTIFACT
MAX_BYTES = 1024 * 1024


def source_archive():
    try:
        return source_bytes(CACHE, SOURCE, SHA256, MAX_BYTES)
    except HTTPError as error:
        if error.code not in (429, 500, 502, 503, 504):
            raise
        error.close()
    # Shared CI runners may exhaust Maven Central's request quota. Keep
    # the same digest, size bound and redirect policy for Google's mirror.
    return source_bytes(CACHE, MIRROR, SHA256, MAX_BYTES)


def prepare_sources(directory):
    """Relocate ZXing so the framework cannot replace an APK's own library.

    javac gets a private source path. Only classes used by the readers are
    compiled. A fresh directory also prevents stale or unrelated Java inputs.
    """
    with zipfile.ZipFile(io.BytesIO(source_archive())) as archive:
        for info in archive.infolist():
            if not info.filename.endswith(".java"):
                continue
            match = re.fullmatch(
                r"com/google/zxing/((?:[a-zA-Z0-9_]+/)*[a-zA-Z0-9_]+\.java)", info.filename
            )
            if not match:
                raise ValueError("Unexpected path in ZXing source archive")
            source = archive.read(info).decode()
            target = Path(directory) / "shiraz/internal/zxing" / match[1]
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(
                "// Relocated for Shiraz to avoid APK class conflicts. See LICENSES/ZXING-NOTICE.txt.\n"
                + source.replace("com.google.zxing", "shiraz.internal.zxing"),
                encoding="utf-8",
            )


if __name__ == "__main__":
    try:
        source_archive()
    except (OSError, ValueError) as exc:
        raise SystemExit(f"Cannot prepare ZXing sources: {exc}") from exc

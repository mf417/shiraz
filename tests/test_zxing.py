# SPDX-License-Identifier: GPL-3.0-only
"""Offline tests for the build-only decoder source dependency."""

import hashlib
import io
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import call, patch
from urllib.error import HTTPError

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
try:
    import bootstrap_zxing as zxing
    import pinned_source
finally:
    sys.path.remove(str(Path(__file__).resolve().parents[1] / 'scripts'))


def archive(name='com/google/zxing/core/Sample.java'):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, 'w') as stream:
        stream.writestr(name, '/* original notice */\npackage com.google.zxing.core;')
        stream.writestr('metadata.txt', 'irrelevant')
    return buf.getvalue()


class DecoderSourceTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.cache = self.root / '.deps/zxing' / zxing.NAME
        for key, value in (('ROOT', self.root), ('CACHE', self.cache)):
            attr = patch.object(zxing, key, value)
            attr.start()
            self.addCleanup(attr.stop)
        opener = patch.object(pinned_source.urllib.request, 'build_opener')
        self.http = opener.start()
        self.addCleanup(opener.stop)

    def test_build_cache_and_namespace(self):
        source = archive()
        self.http.return_value.open.return_value = io.BytesIO(source)
        with patch.object(zxing, 'SHA256', hashlib.sha256(source).hexdigest()):
            self.assertEqual(zxing.source_archive(), source)
            self.assertEqual(self.cache.read_bytes(), source)
            zxing.prepare_sources(self.root / 'out')
        self.http.return_value.open.assert_called_once_with(zxing.SOURCE, timeout=30)
        self.assertEqual(
            [p.relative_to(self.root).as_posix() for p in (self.root / 'out').rglob('*.java')],
            ['out/shiraz/internal/zxing/core/Sample.java'],
        )
        text = (self.root / 'out/shiraz/internal/zxing/core/Sample.java').read_text()
        self.assertIn('/* original notice */', text)
        self.assertIn('package shiraz.internal.zxing.core;', text)
        self.assertFalse((self.root / 'out/metadata.txt').exists())

    def test_rate_limit_uses_the_same_pin_on_the_mirror(self):
        source = archive()
        request = self.http.return_value.open
        request.side_effect = [
            HTTPError(zxing.SOURCE, 429, 'rate limited', {}, None),
            io.BytesIO(source),
        ]
        with patch.object(zxing, 'SHA256', hashlib.sha256(source).hexdigest()):
            self.assertEqual(zxing.source_archive(), source)
        self.assertEqual(
            request.call_args_list, [call(zxing.SOURCE, timeout=30), call(zxing.MIRROR, timeout=30)]
        )
        self.assertEqual(self.cache.read_bytes(), source)

    def test_no_retry_on_redirect_and_no_corrupt_mirror_cache(self):
        request = self.http.return_value.open
        request.side_effect = [
            HTTPError(zxing.SOURCE, 302, 'redirect', {}, None),
            HTTPError(zxing.SOURCE, 503, 'unavailable', {}, None),
            io.BytesIO(b'corrupt'),
        ]
        with self.assertRaises(HTTPError):
            zxing.source_archive()
        request.assert_called_once_with(zxing.SOURCE, timeout=30)
        with self.assertRaises(ValueError):
            zxing.source_archive()
        request.assert_called_with(zxing.MIRROR, timeout=30)
        self.assertFalse(self.cache.exists())

    def test_corrupt_download_and_cache_fail_closed(self):
        self.http.return_value.open.return_value = io.BytesIO(b'corrupt')
        with self.assertRaises(ValueError):
            zxing.source_archive()
        self.assertFalse(self.cache.exists())
        self.cache.parent.mkdir(parents=True, exist_ok=True)
        self.cache.write_bytes(b'changed')
        with self.assertRaises(ValueError):
            zxing.prepare_sources(self.root / 'out')
        self.http.return_value.open.assert_called_once()
        self.assertFalse((self.root / 'out').exists())

    def test_redirect_link_and_traversal_rejected(self):
        self.assertIsNone(
            pinned_source.DirectOnly().redirect_request(
                None, None, 301, '', {}, 'http://example.invalid/'
            )
        )
        self.cache.parent.mkdir(parents=True)
        self.cache.symlink_to(self.root / 'absent')
        with self.assertRaises(ValueError):
            zxing.source_archive()
        self.http.assert_not_called()
        with patch.object(
            zxing, 'source_archive', return_value=archive('com/google/zxing/../outside.java')
        ):
            with self.assertRaises(ValueError):
                zxing.prepare_sources(self.root / 'out')
        self.assertFalse((self.root / 'out').exists())

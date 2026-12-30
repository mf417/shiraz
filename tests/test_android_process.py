# SPDX-License-Identifier: GPL-3.0-only
"""Validate the Rust process bridge SDK and allocator boundaries."""

import ctypes
import os
from pathlib import Path
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]


LIBRARY = ROOT / 'build/libshiraz-android-process.so'


@unittest.skipUnless(LIBRARY.is_file(), 'make build/libshiraz-android-process.so first')
class AndroidProcessBridgeTests(unittest.TestCase):
    def test_build_display_and_sdk(self):
        library = ctypes.CDLL(str(LIBRARY))
        property_get = getattr(library, '__system_property_get')
        property_get.argtypes = (ctypes.c_char_p, ctypes.c_void_p)
        property_get.restype = ctypes.c_int
        display = b'sdk_gphone_x86_64-userdebug 8.1.0 OPM1.171019.011 4944403 dev-keys'
        with patch.dict(
            os.environ,
            SHIRAZ_ANDROID_DISPLAY_ID=display.decode(),
            SHIRAZ_ANDROID_RELEASE='8.1.0',
            SHIRAZ_USE_SDK='27',
        ):
            for name, expected in (
                (b'ro.build.display.id', display),
                (b'ro.build.version.release', b'8.1.0'),
                (b'ro.build.version.sdk', b'27'),
            ):
                output = ctypes.create_string_buffer(92)
                self.assertEqual(property_get(name, output), len(expected))
                self.assertEqual(output.value, expected)
        for sdk in (27, 28, 32, 33):
            with self.subTest(sdk=sdk), patch.dict(os.environ, SHIRAZ_USE_SDK=str(sdk)):
                level = ctypes.create_string_buffer(92)
                self.assertEqual(property_get(b'ro.build.version.sdk', level), 2)
                self.assertEqual(level.value, str(sdk).encode())
                self.assertEqual(library.android_get_device_api_level(), sdk)

    def test_preload_does_not_override_an_apps_own_allocator(self):
        # A host free() paired with an APK's private allocator crashes Gecko.
        library = ctypes.CDLL(str(LIBRARY))
        for name in ('bionic_malloc', 'bionic_calloc', 'bionic_realloc', 'bionic_free'):
            with self.subTest(name=name):
                self.assertFalse(hasattr(library, name))

    def test_bionic_getprogname_uses_package_and_fallback(self):
        library = ctypes.CDLL(str(LIBRARY))
        getprogname = library.bionic_getprogname
        getprogname.argtypes = ()
        getprogname.restype = ctypes.c_char_p
        with patch.dict(os.environ, {'SHIRAZ_PACKAGE': 'org.example.browser'}, clear=False):
            self.assertEqual(getprogname(), b'org.example.browser')
        env_without = {k: v for k, v in os.environ.items() if k != 'SHIRAZ_PACKAGE'}
        with patch.dict(os.environ, env_without, clear=True):
            fallback = getprogname()
            self.assertIsInstance(fallback, bytes)
            self.assertTrue(len(fallback) > 0)


if __name__ == '__main__':
    unittest.main()

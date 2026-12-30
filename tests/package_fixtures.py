# SPDX-License-Identifier: GPL-3.0-only
"""Small, synthetic cross-target packages for the native and WebAssembly builders."""

import io
from pathlib import Path
import struct
import sys
import zipfile


def minimal_dex():
    """Empty DEX with the same header as the native CLI test fixtures."""
    data = bytearray(112)
    data[:8] = b'dex\n035\0'
    struct.pack_into('<III', data, 32, len(data), 112, 0x12345678)
    return bytes(data)


def elf(machine):
    data = bytearray(64)
    data[:7] = b'\x7fELF\x02\x01\x01'
    struct.pack_into('<HHI', data, 16, 3, machine, 1)
    struct.pack_into('<H', data, 52, 64)
    return bytes(data)


def apk(path, entries=(), *, minimum=27, enabled='true', launcher=True, package='org.example.app'):
    with zipfile.ZipFile(path, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        category = 'LAUNCHER' if launcher else 'DEFAULT'
        archive.writestr(
            'AndroidManifest.xml',
            f'''<manifest xmlns:android="http://schemas.android.com/apk/res/android"
                       package="{package}" android:versionName="2.1">
              <uses-sdk android:minSdkVersion="{minimum}" android:targetSdkVersion="32"/>
              <application android:enabled="{enabled}" android:label="Fixture">
                <activity android:name=".MainActivity" android:exported="true">
                  <intent-filter>
                    <action android:name="android.intent.action.MAIN"/>
                    <category android:name="android.intent.category.{category}"/>
                  </intent-filter>
                </activity>
              </application>
            </manifest>''',
        )
        for name, contents in entries:
            archive.writestr(name, contents)
    return path


if __name__ == '__main__':
    root = Path(sys.argv[1])
    apk(root / 'managed.apk')
    apk(root / 'launcher.apk', [('classes.dex', minimal_dex())])
    apk(root / 'sdk32.apk', minimum=32)
    apk(root / 'sdk33.apk', minimum=33)
    apk(root / 'arm.apk', [('lib/arm64-v8a/libexample.so', elf(183))])
    apk(root / 'x86.apk', [('lib/x86_64/libexample.so', elf(62))])
    apk(root / 'bad.apk', [('lib/arm64-v8a/../libbad.so', elf(183))])
    # Android apps sometimes deliver DEX archives alongside ELF files under lib/.
    module = io.BytesIO()
    with zipfile.ZipFile(module, 'w') as archive:
        archive.writestr('classes.dex', minimal_dex())
    sidecar = ('lib/arm64-v8a/libmodule.so', module.getvalue())
    libraries = [(f'lib/arm64-v8a/libpart{i}.so', elf(183)) for i in range(512)]
    apk(root / 'many.apk', [*libraries[:265], sidecar, ('lib/x86_64/libhost.so', elf(62))])
    apk(root / 'over-limit.apk', [*libraries, sidecar])
    with zipfile.ZipFile(root / 'macos.zip', 'w') as archive:
        archive.writestr('Shiraz.app/Contents/Info.plist', b'<plist/>')
        archive.writestr('Shiraz.app/Contents/MacOS/shiraz-app', b'unchanged')

// SPDX-License-Identifier: GPL-3.0-only
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { nodeBuilder } from './builder.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const version = fs.readFileSync(path.join(root, 'VERSION'), 'utf8').trim();
const architecture = process.env.SHIRAZ_ARCH || 'x86_64';
const base = fs.readFileSync(path.join(root, 'dist', `Shiraz-Browser-Base-${version}-${architecture}.AppImage`));
const apk = fs.readFileSync(path.join(root, 'build/apk-fixture/fixture.apk'));
const flatpakBasePath = path.join(root, 'dist', `Shiraz-Flatpak-Base-${version}-${architecture}.flatpak-base`);

const build = await nodeBuilder();
const result = build({ format: 'appimage', version }, apk, base);
if (result.architecture !== architecture || result.package !== 'org.shiraz.fixture' || result.bytes.length <= base.length) {
  throw new Error('assembled AppImage is missing the fixture payload');
}
if (process.env.SHIRAZ_APPIMAGE_OUT) {
  fs.writeFileSync(process.env.SHIRAZ_APPIMAGE_OUT, result.bytes, { mode: 0o755 });
}
console.log(`Browser kit assembled AppImage ${result.package}: ${result.bytes.length} bytes, SHA-256 ${result.sha256}`);

const requireFlatpak = process.env.SHIRAZ_VERIFY_FLATPAK === '1';
if (fs.existsSync(flatpakBasePath) || requireFlatpak) {
  const fpBase = fs.readFileSync(flatpakBasePath);
  const fp = build({ format: 'flatpak', version, allowNetwork: true }, apk, fpBase);
  if (fp.architecture !== architecture || fp.package !== 'org.shiraz.fixture' || fp.appId !== 'io.github.spectre_oss.shiraz.org_shiraz_fixture' || fp.bytes.length <= fpBase.length) {
    throw new Error('assembled Flatpak bundle is invalid or missing fixture payload');
  }
  if (process.env.SHIRAZ_FLATPAK_OUT) {
    fs.writeFileSync(process.env.SHIRAZ_FLATPAK_OUT, Buffer.from(fp.bytes));
  }
  console.log(`Browser kit assembled Flatpak ${fp.appId}: ${fp.bytes.length} bytes, SHA-256 ${fp.sha256}`);
}

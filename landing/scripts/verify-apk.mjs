// SPDX-License-Identifier: GPL-3.0-only
// Exercise both public builders with the same local APK, without launching it.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { nodeBuilder } from './builder.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));

export function verifyApk(build, path) {
  const file = resolve(path);
  const stat = statSync(file);
  if (!stat.isFile() || stat.size > 512 * 1024 * 1024) throw new Error('Expected an APK file of at most 512 MiB.');
  const args = ['pkg', 'prepare', '--arch', 'aarch64', '--apk', file];
  const native = JSON.parse(
    execFileSync(join(root, 'build/bin/shiraz-cli'), args, {
      cwd: root,
      encoding: 'utf8',
      stdio: 'pipe',
      maxBuffer: 16 * 1024 * 1024
    })
  );
  const apk = readFileSync(file);
  const version = readFileSync(join(root, 'VERSION'), 'utf8').trim();
  const web = build({ format: 'inspect', version }, apk);
  assert.equal(web.sha256, createHash('sha256').update(apk).digest('hex'));
  assert.equal(web.sha256, native.apk_sha256);
  assert.equal(web.label, native.title);
  for (const key of ['version', 'architecture', 'min_sdk', 'package', 'application', 'activity', 'native', 'launch_properties', 'application_properties']) {
    assert.equal(web[key], native[key], key);
  }
  assert.deepEqual(
    web.native_libs,
    native.native_payload.map(lib => lib.name)
  );
  return web;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.length !== 3) throw new Error('Usage: verify-apk.mjs <apk>');
  const report = verifyApk(await nodeBuilder(), process.argv[2]);
  console.log(`CLI and WebAssembly agree on ${report.package} (min SDK ${report.min_sdk}, ${report.native_libs.length} ARM64 libraries in this APK).`);
}

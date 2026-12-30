// SPDX-License-Identifier: GPL-3.0-only
import { after, test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { base, digest, version, writeFixtures } from '../tests/builder-fixtures.mjs';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { nodeBuilder } from './builder.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));
const dir = mkdtempSync(join(tmpdir(), 'shiraz-builder-'));
after(() => rmSync(dir, { recursive: true, force: true }));
writeFixtures(dir);
const cli = (...args) => execFileSync(join(root, 'build/bin/shiraz-cli'), ['pkg', ...args], { cwd: root, encoding: 'utf8', stdio: 'pipe' });
const read = file => readFileSync(join(dir, file));
const build = await nodeBuilder();

test('inspection uses the same manifest, ABI selection and launch properties as the CLI', () => {
  for (const name of ['managed.apk', 'arm.apk', 'sdk32.apk']) {
    const apk = read(name);
    const native = JSON.parse(cli('prepare', '--arch', 'aarch64', '--apk', join(dir, name)));
    const web = build({ format: 'inspect', version }, apk);
    assert.equal(web.sha256, digest(apk));
    assert.equal(web.min_sdk, native.min_sdk);
    for (const key of ['package', 'application', 'activity', 'native', 'launch_properties', 'application_properties']) {
      assert.equal(web[key], native[key], key);
    }
    assert.deepEqual(
      web.native_libs,
      native.native_payload.map(lib => lib.name)
    );
  }
});

test('the bundled SDK rejects newer requirements before creating packages', () => {
  const apk = read('sdk33.apk');
  const error = /minSdk 33 exceeds runtime API 32/;
  assert.throws(() => build({ format: 'inspect', version }, apk), error);
  assert.throws(() => build({ format: 'appimage', version }, apk, base('aarch64', 183)), error);
  assert.throws(() => build({ format: 'macos', version, allowNetwork: false, sandbox: true }, apk, read('macos.zip')), error);
  const args = ['prepare', '--arch', 'aarch64', '--apk', join(dir, 'sdk33.apk')];
  assert.throws(() => cli(...args), error);
  assert.equal(JSON.parse(cli(...args, '--runtime-api', '33')).min_sdk, 33);
});

test('large native sets keep DEX sidecars inside the APK and count them against the ABI limit', () => {
  const prepare = file => cli('prepare', '--arch', 'aarch64', '--apk', join(dir, file));
  const native = JSON.parse(prepare('many.apk'));
  const web = build({ format: 'inspect', version }, read('many.apk'));
  assert.deepEqual(
    web.native_libs,
    Array.from({ length: 265 }, (_, i) => `libpart${i}.so`)
  );
  assert.deepEqual(
    web.native_libs,
    native.native_payload.map(lib => lib.name)
  );
  const error = /native library count exceeds 512/;
  assert.throws(() => build({ format: 'inspect', version }, read('over-limit.apk')), error);
  assert.throws(() => prepare('over-limit.apk'), error);
});

for (const [cpu, machine, file] of [
  ['aarch64', 183, 'arm.apk'],
  ['x86_64', 62, 'x86.apk']
]) {
  test('AppImage matches the CLI byte for byte on ' + cpu, () => {
    const image = base(cpu, machine);
    const result = build({ format: 'appimage', version }, read(file), image);
    assert.equal(result.architecture, cpu);
    assert.equal(result.sha256, digest(result.bytes));
    writeFileSync(join(dir, 'base'), image);
    const report = cli('appimage', '--base', join(dir, 'base'), '--apk', join(dir, file), '--output', join(dir, 'out'));
    assert.ok(report.includes(' sha256=' + result.sha256 + ' '));
    assert.deepEqual(Buffer.from(result.bytes), read('out'));
    assert.equal(read('out').subarray(-8).toString(), 'SHIRAZ01');
  });
}

test('the macOS sidecar uses the same native and browser policy flags', () => {
  const result = build({ format: 'macos', version, allowNetwork: false, sandbox: true }, read('arm.apk'), read('macos.zip'));
  cli('macos', '--base', join(dir, 'macos.zip'), '--apk', join(dir, 'arm.apk'), '--output', join(dir, 'out.zip'), '--no-internet');
  assert.deepEqual(Buffer.from(result.bytes), read('out.zip'));
  assert.equal(result.sha256, digest(result.bytes));
});

test('reject stale or mismatched bases, unknown options and unsafe APKs, then reuse the instance', () => {
  const opts = { format: 'appimage', version };
  const apk = read('arm.apk');
  const image = base('aarch64', 183);
  assert.throws(() => build(opts, apk, image.subarray(0, 64)), /base/i);
  assert.throws(() => build(opts, apk, base('aarch64', 62)), /architecture/i);
  assert.throws(() => build({ ...opts, version: version + '.0' }, apk, image), /version/i);
  assert.throws(() => build(opts, read('x86.apk'), image), /arm64-v8a/i);
  assert.throws(() => build(opts, read('bad.apk'), image));
  assert.throws(() => build({ ...opts, extra: true }, apk, image), /unknown field/i);
  assert.throws(() => build({ ...opts, version: 'a'.repeat(4097) }, apk, image), /limit/i);
  assert.throws(() => build(opts, new Uint8Array(), image));
  const result = build(opts, apk, image);
  assert.equal(build({ format: 'inspect', version }, read('managed.apk')).native, false);
  assert.equal(digest(result.bytes), result.sha256);
});

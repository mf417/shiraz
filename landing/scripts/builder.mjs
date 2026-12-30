// SPDX-License-Identifier: GPL-3.0-only
// Exercise the exact browser ABI without a browser or an HTTP server.
import { readFile, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { pathToFileURL } from 'node:url';
import { createBuilder } from '../src/lib/shiraz-builder.mjs';

export async function nodeBuilder() {
  const wasm = await readFile(new URL('../../build/builder/shiraz-assemble.wasm', import.meta.url));
  const module = await WebAssembly.compile(wasm);
  if (WebAssembly.Module.imports(module).length) throw new Error('Expected a standalone WASM module.');
  return createBuilder(await WebAssembly.instantiate(module));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [format, basePath, apkPath, version, outPath, flag] = process.argv.slice(2);
  if (!outPath || !['appimage', 'flatpak', 'macos', 'inspect'].includes(format) || (flag && flag !== '--no-network')) {
    throw new Error('Usage: builder.mjs <format> <base or -> <apk> <version> <output> [--no-network]');
  }
  const options = { format, version };
  if (format === 'macos' || format === 'flatpak') options.allowNetwork = flag !== '--no-network';
  if (format === 'macos') options.sandbox = true;
  const build = await nodeBuilder();
  const result = build(options, await readFile(apkPath), basePath === '-' ? undefined : await readFile(basePath));
  if (format === 'inspect') {
    await writeFile(outPath, JSON.stringify(result));
  } else {
    if (createHash('sha256').update(result.bytes).digest('hex') !== result.sha256) {
      throw new Error('Builder output digest mismatch.');
    }
    await writeFile(outPath, result.bytes, { mode: format === 'appimage' ? 0o755 : 0o644 });
    console.log(`Built ${result.package} for ${result.architecture} (${result.sha256})`);
  }
}

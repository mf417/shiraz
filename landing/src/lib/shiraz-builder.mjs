// SPDX-License-Identifier: GPL-3.0-only
// Shared by the website, offline kit and Node verification. The Rust module
// owns linear memory. Do not retain views across calls that may grow it.
export async function loadBuilder(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Builder download failed (HTTP ${response.status})`);
  const { instance } = response.headers.get('content-type')?.startsWith('application/wasm')
    ? await WebAssembly.instantiateStreaming(response)
    : await WebAssembly.instantiate(await response.arrayBuffer());
  return createBuilder(instance);
}

export function createBuilder({ exports: wasm }) {
  if (typeof wasm.shiraz_build !== 'function') throw new Error('Expected the Shiraz Rust builder.');
  const input = (slot, bytes) => {
    if (!(bytes instanceof Uint8Array) || bytes.byteLength > 0x7fffffff) {
      throw new Error('Invalid builder input.');
    }
    const offset = wasm.shiraz_reserve(slot, bytes.byteLength) >>> 0;
    if (!offset) throw new Error('Input exceeds builder limits or available browser memory.');
    new Uint8Array(wasm.memory.buffer, offset, bytes.byteLength).set(bytes);
  };
  const output = slot => new Uint8Array(wasm.memory.buffer, wasm.shiraz_result(slot) >>> 0, wasm.shiraz_size(slot) >>> 0);
  return (options, apk, base = new Uint8Array()) => {
    try {
      input(0, new TextEncoder().encode(JSON.stringify(options)));
      input(1, base);
      input(2, apk);
      wasm.shiraz_build();
      const result = JSON.parse(new TextDecoder().decode(output(0)));
      if (result.error) throw new Error(result.error);
      if (wasm.shiraz_size(1)) result.bytes = output(1).slice();
      return result;
    } finally {
      wasm.shiraz_reset();
    }
  };
}

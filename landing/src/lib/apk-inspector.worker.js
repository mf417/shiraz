// SPDX-License-Identifier: GPL-3.0-only
import { loadBuilder } from './shiraz-builder.mjs';

self.onmessage = async ({ data: { inspector, file, options, runtime } }) => {
  try {
    const [build, buffer] = await Promise.all([loadBuilder(inspector), file.arrayBuffer()]);
    if (buffer.byteLength !== file.size) throw new Error('APK read incomplete.');
    const apkBytes = new Uint8Array(buffer);
    const prepared = build(options, apkBytes, runtime ? new Uint8Array(runtime) : undefined);
    if (options.format === 'inspect') {
      self.postMessage({ apkBytes, prepared }, [buffer]);
    } else {
      self.postMessage(prepared, [prepared.bytes.buffer]);
    }
  } catch (error) {
    self.postMessage({ error: error?.message || String(error) });
  }
};

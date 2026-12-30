// SPDX-License-Identifier: GPL-3.0-only
// Bundle the small worker with the page. A Blob worker inherits isolation
// from this document even while a previous service worker is being replaced.
import ApkInspector from './apk-inspector.worker.js?worker&inline';

export function inspectApkForBrowser(base, file, runtimeVersion, signal) {
  const version = /^\d+\.\d+\.\d+$/.test(runtimeVersion || '') ? runtimeVersion : __SHIRAZ_VERSION__;
  return runBuilder(base, file, { format: 'inspect', version }, null, signal);
}

/** Discard the worker and its WASM memory on completion, failure or Stop. */
export async function runBuilder(base, file, options, runtime, signal) {
  if (file.size > 512 * 1024 * 1024) throw new Error('Select an APK no larger than 512 MiB.');
  signal.throwIfAborted();
  const worker = new ApkInspector();
  let cancel;
  try {
    return await new Promise((resolve, reject) => {
      cancel = () => reject(signal.reason);
      signal.addEventListener('abort', cancel, { once: true });
      worker.onmessage = ({ data }) => (data.error ? reject(new Error(data.error)) : resolve(data));
      worker.onerror = event => reject(new Error(event.message || 'Could not start the APK inspector.'));
      // Resolve on the page. Relative paths cannot resolve against a blob URL.
      const url = name => new URL(`${base}/${name}`, location.href).href;
      worker.postMessage(
        {
          inspector: url(__SHIRAZ_CLIENT_ASSETS__.inspector),
          file,
          options,
          runtime
        },
        runtime ? [runtime] : []
      );
    });
  } finally {
    signal.removeEventListener('abort', cancel);
    worker.terminate();
  }
}

# Companion applications, build system and packaging

This document describes the current build and runtime boundaries. For commands
see [Rust tooling](../RUST.md), [Web](../WEB.md), [Builder](../BUILDER.md) and
[the SwiftUI launcher](../../macos/Launcher/README.md).
The [earlier design](https://github.com/spectre-oss/shiraz/blob/7a96b372c01db4f8dcebaddb55336564b21c5ac3/docs/spec/companions-build-and-testing.md)
is available for release comparisons.

## Dependency boundaries

```mermaid
flowchart TD
    WEB["shiraz-web"] -->|spawn sibling| CLI["shiraz-cli"]
    SWIFT["Shiraz Launcher"] -->|commands and session IPC| CLI
    CLI --> HOST["ART, platform, registry, session and broker"]
    CLI -->|pkg| PKG["shiraz-pkg"]
    SITE["Builder UI"] --> WORKER["Web Worker"]
    WORKER --> WASM["shiraz-builder-wasm"]
    WASM --> PKG
    PKG --> APK["shiraz-apk"]
    PKG --> OST["shiraz-ostree"]
    TOOLS["shiraz-build"] --> APK
    TOOLS --> OST
    TOOLS --> PKG
```

- [Workspace targets](../../mk/rust.mk) build and test the locked Cargo
  graph. [Product targets](../../mk/products.mk) install executables into
  `build/bin` and the browser module into `build/builder`. Cargo caches
  are private build inputs and can be relocated.
- [Linux packaging](../../mk/packaging.mk) stages runtime libraries, ART,
  boot jars, framework resources, fonts and notices for the target CPU.
  The Linux preloads and warm-pool library use the platform's stable JNI
  filenames. The build obtains them from the Rust cdylib targets.
- [shiraz-build](../../rust/tools/shiraz-build/src) exposes source-only
  commands. The [script adapters](../../scripts/shiraz_build) pass paths
  and structured input to these commands or the CLI. Keep this helper
  out of the installed runtime.
- The [Java runtime](java-framework-and-runtime.md) and native presentation,
  JNI, platform and media code remain necessary for APK execution.
  Native command-line inspection can run without preparing ART.

## APK selection and output

[ApkPayload](../../rust/crates/packaging/shiraz-pkg/src/payload.rs) prepares
the label, package, application, enabled launcher, minimum SDK, native ABI,
selected shared objects and launch properties. All writers compare the
minimum SDK to the bundled API level before extracting native libraries.
Use `pkg prepare --runtime-api` to check against a different runtime
or `--native-dir` to stage a fresh directory of validated libraries.
Use [the CLI command catalog](../../rust/cmd.txt) for supported options.

The file adapters restrict APK input to 512 MiB and base input to 768 MiB.
Native extraction is bounded to 64 libraries, 256 MiB per library and
512 MiB in total. The package writers check the target ELF machine and
reject unsafe native filenames and reserved libraries. Package assembly
does not authenticate a publisher or test the target app.

### AppImage

[The writer](../../rust/crates/packaging/shiraz-pkg/src/appimage.rs) checks
the Rust base marker, version and CPU. It appends a tar/gzip overlay to the
base image, followed by a 48-byte footer.

| Byte range | Contents |
| --- | --- |
| 0 through 31 | SHA-256 of the overlay bytes |
| 32 through 39 | Little-endian unsigned 64-bit overlay size, at most 1 GiB |
| 40 through 47 | ASCII `SHIRAZ01` |

The [launcher](../../rust/apps/shiraz-appimage-run) checks the overlay and
resolves the packaged runtime. The download checksum covers the entire file,
including both the base and footer.

### Flatpak

[shiraz-ostree](../../rust/crates/packaging/shiraz-ostree) writes and reads
the reusable base. Its 16-byte header contains `SHIRAZFP`, a little-endian
32-bit format version and a little-endian 32-bit JSON index length. The
index names the CPU, release and Rust launcher, tree hashes and the runtime
part. The browser and native writers reuse that part and construct an
application overlay with its metadata, desktop entry, icon and payload.
The output is a Flatpak static delta. The base file is an intermediate
artifact. Verify a finished bundle with `scripts/flatpak_smoke.py`.

### macOS and Windows

The macOS build resolves Mach-O dependencies and signs the app on the Mac.
The [sidecar writer](../../rust/crates/packaging/shiraz-pkg/src/macos_bundle.rs)
keeps the signed app's entries and puts per-app data outside it.
The Mac build stages the same managed SDK as Linux through
`make bundled-framework` before signing. The app entry point retains
main-thread Cocoa and ART initialization.
The SwiftUI launcher invokes `build/bin/shiraz-cli` from its selected checkout.
Its shared host uses the versioned newline-delimited `serve-session` protocol.
The [Windows packaging script](../../scripts/build_windows_app.py) handles
the Windows PE dependency and staging steps. See the [backend matrix](../cross_platform.md)
for platform-specific limitations.

## Browser module

[The ABI](../../rust/apps/shiraz-builder-wasm/src/abi.rs) exposes
`shiraz_reserve`, `shiraz_build`, `shiraz_result`, `shiraz_size` and
`shiraz_reset`. The module owns all buffers. Input slots 0, 1 and 2 hold
a JSON request up to 4096 bytes, the runtime base and the APK.
The caller writes into each reserved range after allocation. A later
allocation can grow memory and invalidate earlier JavaScript views.
Output 0 is a JSON result or error. Output 1 contains optional package
bytes. The [JavaScript adapter](../../landing/src/lib/shiraz-builder.mjs)
copies the result before resetting the module in a `finally` block.

The integrated builder creates a worker per operation. The browser runner
uses its `inspect` operation and launches the separate aarch64 Linux runtime
in the browser guest. A packaged WebAssembly module requires no imports.
The static site and offline ZIP include the same assembler.

## Web service

The server serves the page, local catalog, log snapshots, bounded multipart
upload, library launch and WebRTC offer endpoints. Managed runs pass `run`
and the private APK path directly to the adjacent CLI. The web token is
removed from child environments. Desktop window reuse is disabled so that
input and output remain associated with the active web session. The server
uses one active run reservation. Dropping the reservation clears a failed
start. The supervisor cleans up temporary uploads at the end of a run.

The [WebRTC peer](../../rust/apps/shiraz-web/src/webrtc.rs) negotiates
VP8 over UDP with `str0m`. FFmpeg reads 360 × 640 RGB frames. The data
channel carries commands, statuses and logs. See [the web guide](../WEB.md)
for authentication scope, lifetimes and externally supervised sessions.

The [Debian packager](../../rust/tools/shiraz-build/src/web_deb.rs) checks
the server and standalone loader architecture and embeds the systemd unit,
post-install action and license notices. The unit uses a dedicated account
and separate state, cache and runtime directories.

## Verification and release

- `make products-check` covers command dispatch, generated command metadata,
  WASM target checks, archive parity, WebRTC transport and website checks.
- `make web-apk-check` requires a working Linux runtime and exercises an
  upload through Chromium into the sandboxed CLI.
- `make browser-bases-check` compares the CLI and WASM outputs byte for byte
  using the same APK and real architecture-specific runtime bases.
- `make check` adds native, Java, framework and Rust workspace regressions.
  The historical comparison suites are described in [the test guide](../../rust/tests/parity/README.md).
- [CI](../../.github/workflows) verifies source quality and platform builds.
  The main-branch release workflow owns version changes, validates the
  architecture-specific products and generates prerelease and site artifacts.
  Branch builds leave `VERSION` unchanged.

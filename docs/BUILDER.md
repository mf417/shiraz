# Build an app from an APK

The [website builder](https://shiraz.foo/#builder) reads the APK in a
browser worker. It downloads the selected runtime base, checks the published
size and SHA-256, then calls the same Rust packaging code as `shiraz pkg`.
Your APK stays in the browser. The separate [WebRTC service](WEB.md)
executes uploaded APKs on the server.

## Choose a format

| Output | Target CPU | Required input |
| --- | --- | --- |
| AppImage | Linux x86_64 or aarch64 | `Shiraz-Browser-Base-VERSION-ARCH.AppImage` |
| Flatpak | Linux x86_64 or aarch64 | `Shiraz-Flatpak-Base-VERSION-ARCH.flatpak-base` |
| Sidecar ZIP | Apple Silicon | `Shiraz-macOS-Base-VERSION-arm64.zip` |

Select the format, target architecture and APK, then build. The target CPU
belongs to the machine that will run the app. A local base can replace
the published download. Verify its checksum against a trusted release
before selecting it. Changing a filename cannot change an ELF architecture.
Use a current base. Rust rejects Linux bases that lack the launcher marker,
contain an incompatible architecture or conflict with the selected release.

The bundled framework selects Android 12L, API 32. Both the native and
browser assemblers check `minSdkVersion` against that level before extracting
libraries. A newer `targetSdkVersion` alone does not disqualify an app.
For an APK requiring API 33, use `./bin/shiraz run app.apk --use-sdk 33`
with the local runtime and check its required APIs separately.

The AppImage contains a `SHIRAZ01` overlay. The launcher checks its
hash before reading the APK and launch metadata. Flatpak uses a compressed
OSTree runtime part and a per-app overlay. It derives the app ID from the
package name. Its network toggle changes the Flatpak permissions.
The macOS ZIP keeps the signed `Shiraz.app` intact next to `AppData/`.
Extract the whole directory and keep the two together. A sidecar build
does not sign the app or the APK.

## Build with the CLI

From the repository root, use a trusted APK and matching release bases.
A native runtime installation is optional for these assembly commands.

```sh
make cli
version=$(cat VERSION)
arch=$(uname -m)
apk=/path/to/app.apk
./bin/shiraz pkg prepare --apk "$apk" --arch "$arch" --runtime-api 32
./bin/shiraz pkg appimage --apk "$apk" \
  --base "dist/Shiraz-Browser-Base-$version-$arch.AppImage" --output dist/Example.AppImage
./bin/shiraz pkg flatpak --apk "$apk" \
  --base "dist/Shiraz-Flatpak-Base-$version-$arch.flatpak-base" --output dist/Example.flatpak
```

`pkg prepare` prints the selected components, ABI, native payload
and launch properties as JSON. `--runtime-api` lets you check the APK
against a different runtime level. It defaults to 32. This option only
checks compatibility and leaves the SDK in an existing base unchanged.
Pass `--native-dir` with a **new** path to stage selected libraries.
The CLI prints a SHA-256 for the complete package. For AppImage it also
prints `overlay_sha256` for the embedded payload.

For a signed Apple Silicon base use the macOS writer. The sandbox is enabled
by default. `--no-internet` can be used with the macOS and Flatpak writers.

```sh
./bin/shiraz pkg macos --apk "$apk" \
  --base "dist/Shiraz-macOS-Base-$version-arm64.zip" --output dist/Example.zip
```

On Linux, use the appropriate command for the downloaded file. Pass
`--version` to the launcher for a first check. Running the app itself
requires separate compatibility and sandbox checks.

```sh
chmod +x dist/Example.AppImage
dist/Example.AppImage --version
flatpak install --user ./dist/Example.flatpak
flatpak run io.github.spectre_oss.shiraz.org_example_app --version
```

Replace the example Flatpak ID with the ID shown by the builder.

## Build the website and module

Use a current stable Rust toolchain and Node 24. See
[the workspace guide](RUST.md) for prerequisite checks.

```sh
rustup target add wasm32-unknown-unknown
make builder-check
npm ci --prefix landing
make landing-check
make landing-build
make landing-dev
```

To compare the native CLI with the browser module on a local APK, run
`make builder-apk-check APK=/path/to/app.apk`. This builds both tools and
compares their ARM64 package metadata, launch properties, digest and native
library names. The check runs locally without uploading or launching the
APK. It checks just the specified file. Use [CLI inspection](DEVELOPMENT.md#launch-a-split-apk)
to include configuration APKs.

`make builder` produces `build/builder/shiraz-assemble.wasm` from
[shiraz-builder-wasm](../rust/apps/shiraz-builder-wasm). The site asset
step builds and copies this file. CI can supply the module from the
same revision with `SHIRAZ_PREBUILT_WASM=1`. See the [frontend guide](../landing/README.md)
for browser tests.

The [worker](../landing/src/lib/apk-inspector.worker.js) loads the module
through [shiraz-builder.mjs](../landing/src/lib/shiraz-builder.mjs).
`loadBuilder(url)` returns a function accepting `(options, apkBytes, baseBytes)`.
The two inputs use `Uint8Array`. Every request supplies `version` and a
`format` of `inspect`, `appimage`, `flatpak` or `macos`. Inspection needs no
base and selects aarch64 for the browser runner. Flatpak and macOS require
`allowNetwork`. macOS also requires `sandbox`. Package results include
`bytes`, `sha256`, `architecture` and `package`. Each UI operation releases
its worker on completion, failure or cancellation.

The release ZIP contains the standalone Linux builder and module. Extract
it into an empty directory, serve that directory with
`python3 -m http.server 8000 --bind 127.0.0.1`, then open
<http://127.0.0.1:8000/>. Supply a local checked base for offline use.
The ZIP contains no APK or runtime base.

## Produce reusable Linux bases

Use a native Linux host for each architecture. Prepare the dependencies
from [the development guide](DEVELOPMENT.md) and build the no-AOT stages
from the repository fixture. The same targets run in
[the release workflow](../.github/workflows/browser-appimage.yml).

```sh
make runtime apk-fixture
make appimage APK=build/apk-fixture/fixture.apk NAME=Shiraz-CI-Fixture AOT=0
make flatpak APK=build/apk-fixture/fixture.apk NAME=Shiraz-CI-Fixture AOT=0
make browser-bases
make browser-bases-check
```

`make browser-bases` strips the APK, native payload and app-specific
metadata from the existing stages and writes versioned bases and SHA-256
files to `dist/`. Override `BROWSER_APPDIR` and `BROWSER_FLATPAK_STAGE`
to use other no-AOT stages. Rebuild both bases when the runtime changes.

`make browser-bases-check` verifies their checksums, assembles both formats
with the CLI and the compiled WASM module and compares the resulting bytes.
It also checks the AppImage launcher and validates the Flatpak. Set
`TEST_FLATPAK_INSTALL=yes` to require installation into a temporary user
directory. Set `BROWSER_CLI=dist/rust-cli/bin/shiraz` to verify a prepared
standalone release. For Apple Silicon the corresponding host test is
`make macos-browser-base-check` on a prepared Mac.

## Package and test the site

On an ARM64 Linux build host run `make browser-runtime` after staging the
fixture AppDir. The command checks the Rust launcher, adds the boot and
framework caches, and writes a Zstandard-compressed EROFS disk and checksum
under `dist/`. Install `erofs-utils` 1.8 or later. To test an existing ARM64
stage on a different architecture, set `BROWSER_APPDIR` to its path and
`BROWSER_AOT=0` to omit ahead-of-time compilation.

Collect the version-matched AppImage bases for both Linux architectures and
their adjacent `.sha256` files under `dist/`. Include the Flatpak bases, macOS
base and ARM64 disk with checksums when available. Run these commands on the
packaging host with the current Rust toolchain and Node 24.

```sh
npm ci --prefix landing
make landing-build
make browser-site
```

The result includes `build/pages-site/` and the offline ZIP in `dist/`.
Only the website contains the runtime downloads. The browser runner checks
the Rust launcher before staging an APK on a newly mounted disk or restored
snapshot. For the full Chromium check with a staged ARM64 disk, install
Playwright Chromium following [the workspace guide](RUST.md#verification)
and run the following with the Android fixture tools installed.

```sh
make browser-fixture
make browser-site-check
```

## Limits

Use one APK with an enabled launcher. Managed APKs and matching 64-bit native
libraries can be packaged. For a split install or an ARM64 app on x86_64,
use the [native CLI](../README.md) with the appropriate splits or a
prepared Digitalis runtime. A package archive alone does not establish
Android API coverage, signature trust, graphics support or working input.

The assembler accepts APKs up to 512 MiB and bases up to 768 MiB. Browser
memory can run out sooner because assembly needs the inputs and output
together. The AppImage launcher caps the expanded overlay at 1 GiB.

The [shared APK reader](../rust/crates/apk/shiraz-apk/src/native.rs)
accepts up to 512 entries for the selected ABI, with a limit of 256 MiB
per entry and 512 MiB in total after decompression. Some APKs store DEX
modules or data files with a `.so` suffix. Recognized data files count
toward the limits and stay in the original APK. Only verified ELF libraries
enter the native library directory. Unsafe filenames, reserved system
libraries, links and mismatched ELF architectures fail packaging.

Rebuild the base when updating its Rust launcher. Older launchers can
reject a package with more than 64 libraries during extraction.

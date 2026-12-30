# Rust workspace and tooling

Use [rust/Cargo.toml](../rust/Cargo.toml) for all Shiraz host development.
The CLI, web service and browser builder live in this workspace. The source
tree has one lockfile for these products. The desktop entry points use the
same installed executable, and the WebAssembly worker shares the CLI's
parsers and package writers.

## First build

From the repository root on Linux, use a current stable Rust toolchain, a
C toolchain, Make, Python 3.12 and Node 24 with npm. Use
[the development guide](DEVELOPMENT.md) for native library prerequisites,
the Nix shells, JDK 17, ART, fonts and platform-specific setup.

```sh
rustup target add wasm32-unknown-unknown
make help
make doctor
make products
./bin/shiraz --version
./bin/shiraz pkg --help
./build/bin/shiraz-web --version
```

`make doctor` checks the toolchain, WebAssembly target directory and workspace
metadata and reports the active profile. It also checks for an FFmpeg VP8
encoder and Playwright. These last two are optional for a CLI build.

Use `make cli` to build just the native CLI and its companion processes.
It can inspect an APK before a runtime is installed. Executing DEX additionally
requires the host ART, Java framework and native bridges. Once the dependencies
in [Prepare a build environment](DEVELOPMENT.md#prepare-a-build-environment)
are ready, try a trusted APK.

```sh
make runtime
./bin/shiraz inspect /path/to/app.apk --use-sdk 32
./bin/shiraz plan /path/to/app.apk --use-sdk 32 --output -
./bin/shiraz run /path/to/app.apk --use-sdk 32
```

The same commands accept `--use-sdk 27` and `--use-sdk 33`. A profile selects
SDK behavior and resources for the installed framework. It does not guarantee
support for every Android API or native library. See [app results](tested.md)
and [Linux isolation](../SECURITY.md) before running downloaded APKs.

Use `--output -` to pipe a plan from either the standalone CLI or the checkout.
The JSON includes the same report as `inspect` plus packaging information.
`--use-sdk` selects the inspection profile. Prebuilt packages use the API level
in their base runtime. A plan neither executes the APK nor builds a package.

For a [split APK](DEVELOPMENT.md#launch-a-split-apk), pass the same
`--native-split` and `--resource-split` arguments to `inspect`, `plan`
and `run`. Inspection keeps the base report intact and lists each additional
file under `splits` with its own digest and native library inventory.
A split plan reports `packaging.supported` as `false` because the package
writers accept a single APK.

In a checkout, `make plan APK=/path/to/app.apk ARGS="--use-sdk 33"` writes
`build/app-plan.json`. Set `PLAN_OUTPUT` to choose another file under
`build/`, `dist/` or `context/`. Use `make -s plan APK=/path/to/app.apk PLAN_OUTPUT=-`
for JSON on standard output.

## Where to make changes

| Path from the repository root | Responsibility |
| --- | --- |
| [rust/apps](../rust/apps) | Executables, CLI argument parsing, HTTP and WebRTC, browser ABI and the standalone loader |
| [rust/crates/core](../rust/crates/core) | Domain types and wire formats |
| [rust/crates/apk](../rust/crates/apk) | Bounded APK, DEX, resource and manifest readers, signatures and catalogs |
| [rust/crates/art](../rust/crates/art) | ART commands, launch metadata, AOT and the warm pool |
| [rust/crates/host](../rust/crates/host) | Platform integration, isolation, graphics, native ABI selection and desktop support |
| [rust/crates/ndk](../rust/crates/ndk) | Android native interfaces, loader and media support |
| [rust/crates/services](../rust/crates/services) | Sessions, registry, service workers and broker |
| [rust/crates/packaging](../rust/crates/packaging) | `shiraz-pkg` for APK payloads and archives, `shiraz-ostree` for Flatpak data |
| [rust/tools/shiraz-build](../rust/tools/shiraz-build) | Source-only generators, test probes, staging and release packaging |
| [rust/tests](../rust/tests) | Scenario and differential test harnesses |
| [mk/products.mk](../mk/products.mk) | Product builds, installation layout and developer commands |
| [mk/rust.mk](../mk/rust.mk) | Workspace checks, generated CLI reference and comparison tests |
| [mk/packaging.mk](../mk/packaging.mk) | Linux launchers, standalone builds, bases and Debian packaging |
| [landing](../landing) | Website, browser worker, offline builder and UI checks |
| [packaging/web](../packaging/web) | Debian service and installation policy |

Run `make rust-doc` on Linux to generate the workspace API reference and
check its internal links and HTML. Open `rust/target/doc/shiraz_pkg/index.html`
for the shared package API, or choose another crate under `rust/target/doc`.
When `CARGO_TARGET_DIR` is set, use its `doc` subdirectory.

Keep APK interpretation, validation and output formats in the shared crates.
The CLI handles paths and process invocation. The worker moves buffers between
the UI and Rust. A change to a package format should include a native test
and a test that builds the same input with the compiled WebAssembly module.

The Java compatibility layer under `java/`, ART and the adapters under
`native/` and `include/` provide Android behavior and platform access.
The macOS launcher is a SwiftUI client. Python scripts bootstrap dependencies,
stage platform files and drive tests. Their [build adapters](../scripts/shiraz_build)
call the Rust tools for APK and runtime metadata.

## Products

| Command | Result |
| --- | --- |
| `make cli` | `build/bin/shiraz-cli` and `shiraz-daemon`, plus `shiraz-sandbox-exec` on Linux |
| `make web` | The CLI set and its sibling `build/bin/shiraz-web` |
| `make web-run` | [WebRTC host](WEB.md) on `127.0.0.1:8080` with the local runtime |
| `make builder` | [Browser assembler](BUILDER.md) at `build/builder/shiraz-assemble.wasm` |
| `make builder-apk-check APK=/path/to/app.apk` | Compare the Rust CLI and WebAssembly builder on one local APK without running it |
| `make build-tools` | `build/bin/shiraz-build` for repository scripts |
| `make products` | All four build targets above, without starting a service |
| `make runtime` | Host libraries and framework together with the CLI |
| `make startup-benchmark APK=/path/to/app.apk` | [Opening measurements](DEVELOPMENT.md#measure-app-opening) with disposable profiles and caches |
| `make rust-digitalis-proxies` | Optional [ARM64 adapters](DEVELOPMENT.md#rust-cli-with-digitalis) for an x86_64 Digitalis installation |
| `make bundled-framework` | SDK 32 framework for packaging at `build/bundled/shiraz-framework.jar` |
| `make browser-bases` | Reusable AppImage and Flatpak inputs for the host architecture |
| `make browser-runtime` | ARM64 disk for the in-browser runner from a staged ARM64 AppDir |
| `make browser-site` | `build/pages-site/` and an offline builder ZIP from the prepared website and release bases |
| `make rust-standalone` | Copyable Linux bundle at `dist/rust-cli/bin/shiraz` |
| `make web-deb` | Linux Debian package with the WebRTC server and standalone CLI |
| `make appimage APK=/path/to/app.apk` | Native Linux package with a Rust launcher |
| `make flatpak APK=/path/to/app.apk` | Native Flatpak bundle |

Native product targets default to release mode. Use `make products RUST_PROFILE=debug`
for a faster rebuild. The browser module always uses the release profile.
Set `CARGO_TARGET_DIR` to relocate Cargo's cache. The product and standalone
targets resolve relative paths from the repository root. Quote paths that
contain spaces, as in `make products CARGO_TARGET_DIR="build/Cargo cache"`.
Use `build/bin` and `build/builder` as the product locations in either
profile. `make clean` deletes `build/`, including any cache there, the
staged tools and the generated runtime.

## Updating an existing checkout

1. Rebuild with `make products` and `make runtime`. The source launchers in
   `bin/` resolve the checkout and execute `build/bin/shiraz-cli`. Keep the
   helper binaries adjacent when staging the tools. The CLI resolves
   its daemon and Linux sandbox helper in this directory. A missing
   helper is an installation error. Re-run `install-desktop` for
   shortcuts created by an old installation or after moving the checkout.
2. Replace any `python3 -m shiraz` or `PYTHONPATH=src` launch command with
   `./bin/shiraz`. For deployments, install the standalone CLI or the web
   package. Regenerate any custom job unit with `shiraz job-service-unit`.
3. Rebuild [runtime bases](BUILDER.md) and website assets together.
   Linux bases must identify the Rust launcher. Old unmarked bases fail
   validation. Restart any running service after updating its binaries.
4. For Android apps that request package installation, run a registered
   session with its package broker, or use the macOS launcher inbox.
   Standalone APKs cannot start a second host installer on their own.
5. Keep APKs and persistent app data separate from build output. Updating
   source tools requires no registry or data deletion.

## Verification

```sh
make rust-fmt rust-clippy rust-test
make rust-cmd-check rust-wasm-check
make builder-check
npm ci --prefix landing
landing/node_modules/.bin/playwright install --only-shell chromium
make products-check
```

`make products-check` combines product entry-point checks, the generated CLI
reference, WASM compatibility, browser and native packaging tests, local
[WebRTC video and input](WEB.md#verification) and website checks. Install
FFmpeg with libvpx and Chromium's system libraries for the streaming test.
Run `make web-apk-check` on an isolation-capable host to upload and exercise a
real fixture APK through the service. For fully client-side execution, see
[`make browser-site-check`](BUILDER.md#package-and-test-the-site).
Run `make check` with the complete native prerequisites before committing.
When CLI arguments change, run `make rust-cmd` to regenerate
[rust/cmd.txt](../rust/cmd.txt) and [rust/cmd.yml](../rust/cmd.yml).

On macOS 27 with Swift 6.4 or newer, run `make launcher-check` to verify
the [SwiftUI launcher](../macos/Launcher/README.md). It checks the CLI
version, imports metadata from a generated APK, exchanges messages with
the Rust host and verifies the local signature on the app bundle.

Use `make rust-ipc-check` for a focused check of warm pool sockets and
daemon resource ownership on Linux or macOS. This check needs no ART setup.

Four Rust integration tests need additional dependencies and are ignored
by the default workspace run. Each target below includes its integration test.

| Command | Requirements and coverage |
| --- | --- |
| `make rust-broker-check` | Linux and standalone ART. Exercises the [Android service client and Rust broker](DEVELOPMENT.md#check-the-service-broker) across process boundaries. Included in `make check` on Linux. |
| `make rust-sdk-check` | Linux and standalone ART. Builds the runtime and fixture and exercises [managed SDK behavior](DEVELOPMENT.md) on 27, 32 and 33. |
| `make rust-platforms-check` | Set `ANDROID_HOME` to an SDK with `platforms/android-27/android.jar` through `android-33/android.jar`. Verifies the resource importer against every platform in a temporary directory. |
| `make rust-audio-check` | Linux with PipeWire, PipeWire-Pulse, WirePlumber and the SPA test plugins. Checks mono and stereo input with a generated tone on a private server. |

Optional comparisons use `make rust-parity` and `make rust-reference-e2e`.
[The reference runner](../rust/tests/reference.py) extracts the pinned
pre-migration revision `7a96b372` from local Git history into a temporary
directory for each suite. Shallow checkouts may need to fetch that revision.
See [optional local APK tests](../rust/tests/e2e/README.md#local-apks) for
running the Delta Chat and OsmAnd scenarios with your own files.
Only these historical checks need the archived host modules. Product builds
and launches never read them. References to old host source files in Rust
comments describe the behavior at that pinned revision.

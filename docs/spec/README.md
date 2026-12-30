# Shiraz Architecture & Technical Specification

See [Rust workspace and tooling](../RUST.md) for executable paths, commands
and current package boundaries. The versioned subsystem specifications
record design intent, protocol layouts and historical implementation details.
For launch policy, consult [the current security model](../../SECURITY.md).

---

## 1. System Overview

Shiraz executes unmodified Android APKs directly on native desktop and mobile Linux hosts without booting an Android OS image, virtual machine, LXC container, kernel Binder driver, or GTK stack. It pairs a host control plane (APK inspection, package registry, multi-process service broker, warm ART standby daemon, and OS sandbox) with standalone **ART**, an Android API 35 Java framework subset, and native host adapters (SDL2, EGL/GLES, Vulkan, Skia Ganesh, PipeWire/ALSA/CoreAudio/WASAPI, FFmpeg/VideoToolbox/Media Foundation).

```mermaid
flowchart TD
    APK["Unmodified APK / Native Split"] --> INSPECT["Rust CLI, APK inspection, AXML/ARSC, SQLite registry, F-Droid"]
    INSPECT --> DAEMON["ShirazDaemon & HostSession: AOT Cache, MemoryWarmer, WarmArtPool, Sandbox"]
    DAEMON -->|"AF_UNIX SEQPACKET + SCM_RIGHTS or direct/sandboxed spawn"| ART["Standalone Host ART (dalvikvm): boot.art + framework.odex + app.odex"]
    ART <-->|"1ZHS 12B framed AF_UNIX (SHIRAZ_BROKER_FD)"| BROKER["ServiceBroker & Schedulers: Services, Receivers, Jobs, Sync, Accounts, PendingIntent"]
    ART --> JAVA["Java Runtime & Android API 35 Layer: java/shiraz/runtime + java/android (4,445 classes)"]
    JAVA -->|"JNI + LD_PRELOAD + Bionic / Guest Loaders"| NATIVE["Native Bridges & 15 NDK Libraries (native/): SDL2, Skia Ganesh, EGL/Vulkan, Audio, Media, SQLite"]
    NATIVE --> HOST["Host OS: Linux Wayland/X11 + GBM/DMA-BUF | macOS Metal/ANGLE | Windows Win32/DXGI"]
    WEB["Rust WebRTC server"] --> INSPECT
    MAC["SwiftUI launcher"] --> INSPECT
    INSPECT --> PKG["shiraz-pkg and shiraz-ostree"]
    BUILDER["Browser worker and Rust WASM module"] --> PKG
```

---

## 2. Specification Index

| # | Document | Subsystems Covered | Primary Source Roots |
|---|---|---|---|
| **01** | [APK Inspection & Package Registry](apk-and-package-registry.md) | Bounded APK, AXML, resources, DEX, signature checks and registry | `rust/crates/apk/`, `rust/crates/services/shiraz-registry/` |
| **02** | [Runtime Launch, Warm Pool & AOT Cache](runtime-launch-and-warm-pool.md) | ART commands, profiles, daemon, session supervision and warm pools | `rust/crates/art/`, `shiraz-session`, `shiraz-daemon` |
| **03** | [Service Broker & Background IPC](service-broker-and-background-ipc.md) | Services, receivers, jobs, sync, accounts and pending intents | `shiraz-broker`, `shiraz-wire`, `shiraz-session` |
| **04** | [Security Model & Sandboxing](security-and-sandboxing.md) | Launch policy, native helpers, platform confinement and permissions | `shiraz-sandbox`, `shiraz-sandbox-exec`, `native/` |
| **05** | [Native Graphics, Presentation & Media](native-graphics-and-media.md) | SDL2, Skia, EGL, GPU surfaces, input and media | `native/`, `include/`, `rust/crates/host/` |
| **06** | [Core NDK, Guest Loaders & ART Patches](native-ndk-and-guest-loaders.md) | Android native interfaces, guest loading and ART patches | `rust/crates/ndk/`, `native/`, `patches/` |
| **07** | [Java Runtime & Android Framework](java-framework-and-runtime.md) | Android framework classes, resources, runtime adapters and JNI | `java/`, `native/`, `shiraz-art` |
| **08** | [Companions, Build, Packaging & Testing](companions-build-and-testing.md) | WebRTC, browser builder, packaged launchers, CI and tests | `rust/apps/`, `rust/crates/packaging/`, `landing/`, `mk/` |
| **09** | [Rust Refactor Blueprint](rust-refactor-blueprint.md) | Historical migration plan and organization | [Current layout](../RUST.md#where-to-make-changes) |

### Related Existing Guides
- [Documentation Index](../README.md) · [Development Guide](../DEVELOPMENT.md) · [Cross-Platform Architecture](../cross_platform.md)
- [Framework APIs Goal](../framework_final_goal.md) · [NDK Libraries Goal](../ndk_final_goal.md) · [Missing Android Libraries](../MISSING_ANDROID_LIBRARIES.md)
- [macOS Goal](../macos_final_goal.md) · [Windows Goal](../windows_final_goal.md) · [Tested Applications](../tested.md)
- [Browser Builder](../BUILDER.md) · [Web Runner](../WEB.md) · [AI Contributing](../AI_CONTRIBUTING.md) · [Security Policy](../../SECURITY.md)

---

## 3. Codebase inventory

The [workspace inventory](../RUST.md#where-to-make-changes) groups the Rust
crates by responsibility. [Product targets](../RUST.md#products) describe
the installed layouts. The web service and CLI are separate executables.
The WebAssembly builder can prepare packages without either executable.

## 4. Cross-Cutting Wire Protocols & Storage Formats

The following formats cross process and package boundaries.

| Protocol / Format | Magic / Framing | Producers ↔ Consumers | Spec |
|---|---|---|---|
| **WarmPool handoff** | `AF_UNIX` `SOCK_SEQPACKET`, `READY\n`, big-endian `u32` lengths + `SCM_RIGHTS` `[broker_fd, stdout_fd, stderr_fd]` | `shiraz-art` ↔ `shiraz-warm-pool-jni` / `WarmPoolRunner.java` | [Spec 02](runtime-launch-and-warm-pool.md) |
| **Daemon control IPC** | Newline-delimited JSON on `$XDG_RUNTIME_DIR/shiraz/control.sock` + atomic `status.json` | Wisp / `shiraz-ctl` / `shiraz-launch` ↔ `shiraz-daemon` | [Spec 02](runtime-launch-and-warm-pool.md) |
| **Launcher session IPC** | Newline-delimited JSON (`protocol: 1`, 4096 B cap) over stdin/stdout (`serve-session`) | macOS `ShirazLauncher` ↔ `shiraz-session` | [Spec 02](runtime-launch-and-warm-pool.md), [Spec 08](companions-build-and-testing.md) |
| **ServiceBroker IPC (`1ZHS`)** | 12-byte LE header (`1ZHS` + flags + payload len + fd count) + `SCM_RIGHTS` + peer creds | `ServiceBrokerClient.java` / `native/ipc_channel.cpp` ↔ `shiraz-broker` | [Spec 03](service-broker-and-background-ipc.md), [Spec 06](native-ndk-and-guest-loaders.md) |
| **BinderTransport RPC** | 40-byte big-endian Unix `SOCK_SEQPACKET` frame + `SCM_RIGHTS` | `BinderTransport.java` ↔ `ServiceRunner` / `ActivityRunner` | [Spec 07](java-framework-and-runtime.md) |
| **Package Registry DB** | SQLite `registry.sqlite` (`PRAGMA user_version = 20`, 19 tables, 5 triggers, `flock` leases) | `shiraz-registry` and `shiraz-broker` | [Spec 01](apk-and-package-registry.md), [Spec 03](service-broker-and-background-ipc.md) |
| **App Metadata & Prefs** | Java `Properties.load` (`application.properties`), binary `.spr` (`0x53505231` atomic fsync) | `shiraz-apk` ↔ `ActivityRunner.java` / `HostPreferences.java` | [Spec 01](apk-and-package-registry.md), [Spec 07](java-framework-and-runtime.md) |
| **Shared Frame & Embed** | `SHZFRAM1` (`0x53485a4652414d31`) sealed memfd, `SHZF` (`0x465a4853`) 4 KiB header + BGRA mmap, `SHB1` (`0x53484231`) DMA-BUF | `native/shared_frame.cpp`, `presentation.cpp`, `hardware_buffer.cpp` ↔ `ShirazLauncher` | [Spec 05](native-graphics-and-media.md), [Spec 08](companions-build-and-testing.md) |
| **AppImage / Flatpak Bundles** | `SHIRAZ01` 48 B trailer (SHA-256 + `u64` size + magic) and `SHIRAZFP` header + OSTree static-delta (`0xE5890001`) | `shiraz-pkg` and `shiraz-ostree` ↔ AppImage launcher / Flatpak | [Spec 08](companions-build-and-testing.md) |

---

## 5. Scope and compatibility

- The CLI and standalone loader use the same Rust process and packaging code.
  Linux sandbox and warm-launch support depend on the host kernel and session
  settings.
- Android SDK profiles and NDK symbol inventories describe available surfaces.
  Verify behavior with the target APK, CPU, display and runtime.
- Treat old host-language names, source paths and test totals in earlier
  specifications as historical. Use [the current verification commands](../RUST.md#verification)
  when evaluating a release.

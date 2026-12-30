# Differential tests

From the repository root run `make rust-parity`. Use
`make rust-parity RUST_PROFILE=debug` to reuse debug CLI and daemon binaries.
The suites compare Rust behavior against the last pre-migration host using
temporary APK, IPC, registry, launch and package fixtures.

[reference.py](../reference.py) reads a pinned Git archive, extracts only the
reference modules and fixture helpers into a temporary directory, and sets up
the test import path. Fetch the pinned commit if a shallow checkout lacks it.
No product command runs this script. The comparisons require Python 3.12,
the Rust toolchain, Git and the Linux test dependencies in
[the Rust workflow](../../../.github/workflows/rust.yml).

The [optional local APK settings](../e2e/README.md#local-apks) enable
Delta Chat and OsmAnd inspection and registry comparisons. The comparison
uses the base APK. The Rust scenario suite also checks the native split.

Use `make rust-e2e` for current product entry points and
`make rust-reference-e2e` for the separate [scenario suite](../e2e/README.md).

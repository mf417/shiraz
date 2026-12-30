# Historical scenario tests

These four tiers exercise the Rust workspace against scenarios and fixtures
from the pre-migration host. [The reference runner](../reference.py) stages
a pinned copy outside the checkout. The current [product checks](../../../docs/RUST.md#verification)
are independent of Git history.

## Layout

- `__init__.py` — Package marker
- `runner.py` — `unittest` CLI runner with tier filtering, mode switching, threshold auditing, and `commit_guard` / line-length hygiene checks
- `fixtures.py` — Pure Python stdlib dynamic fixture generators (APK/ZIP, DEX, AXML/XML, `resources.arsc`, ELF32/64, PNG/WebP/JPG, `1ZHS`, `WarmPool`, `SyncDispatch`, `.spr`, `SHZMAP2`, `SHZF`, sysfs `big.LITTLE`/`devfreq`, NixOS `/proc/self/maps` + `_shiraz-env.sh`, device profiles, sandbox `plan.json`, isolated XDG workspaces)
- `adapters.py` — Mode adapter (`python`, `rust`, `parity`, `dry-run`), `@tier`/`@feature` tagging decorators, multicall `argv[0]` CLI executor, `shiraz-sandbox-exec` driver, `shiraz-daemon` lifecycle handle, Landlock ABI probe, and `commit_guard` validator
- `test_tier1_core_host.py` — Tier 1 primary behavior tests (Features 2–14, 20)
- `test_tier1_apk_services_runtime.py` — Tier 1 primary behavior tests (Features 15–19, 21–30)
- `test_tier2_core_host.py` — Tier 2 boundary & corner-case tests (Features 2–14, 20)
- `test_tier2_apk_services_runtime.py` — Tier 2 boundary & corner-case tests (Features 15–19, 21–30)
- `test_tier3_pairwise.py` — Tier 3 cross-feature pairwise interaction tests (>=29 tests)
- `test_tier4_scenarios.py` — Tier 4 real-world workload scenarios (>=7 scenarios)

## Usage

Use Python 3.12 with a full Git checkout and the Linux dependencies listed in
[the Rust workflow](../../../.github/workflows/rust.yml).

```sh
# Build the native CLI set and run all tiers
make rust-reference-e2e RUST_PROFILE=debug

# Run a single tier against those debug binaries
SHIRAZ_RUST_PROFILE=debug python3 rust/tests/reference.py e2e --tier 1 --verbose
```

Run `make rust-parity` for direct differential checks. The harness writes
temporary fixtures under the system temporary directory.

## Repository Hygiene (`scripts/commit_guard.py` & `ruff.toml`)

- Every `.py` file must include `# SPDX-License-Identifier: GPL-3.0-only`, keep lines `<= 100` characters, and remain `ruff` clean (`E4`/`E9`/`F` + formatting).
- Zero static binaries (`.apk`, `.dex`, `.so`, `.sqlite`, `.zip`, `.jar`, `.png`, etc.), zero literal NUL bytes, zero symlinks, zero `> 1 MiB` files, and zero forbidden directories (`data`, `build`, `dist`, `runs`, `docs`, `__pycache__`) may be committed under `rust/tests/e2e/`.
- All binary fixtures and Unix sockets are synthesized dynamically inside `tempfile.TemporaryDirectory` at test runtime and cleaned up on teardown.

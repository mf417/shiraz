# SPDX-License-Identifier: GPL-3.0-only
# Workspace development, verification and comparisons with the historical fixture.
RUST_NDK_LIBS := -p shiraz-binder -p shiraz-elf-loader -p shiraz-icu -p shiraz-media -p shiraz-window
RUST_NDK_PACKAGES := -p shiraz-ndk $(RUST_NDK_LIBS)

.PHONY: rust-doc rust-cmd rust-cmd-check
rust-doc:
	RUSTDOCFLAGS="$(RUSTDOCFLAGS) -D rustdoc::broken_intra_doc_links -D rustdoc::invalid_html_tags" \
		$(CARGO) doc --locked --manifest-path $(RUST_MANIFEST) --workspace --no-deps
rust-cmd:
	python3 scripts/generate_rust_cmd.py
rust-cmd-check:
	python3 scripts/generate_rust_cmd.py --check
	python3 rust/tests/test_generate_cmd.py
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) -p shiraz-cli --test cmd_catalog

.PHONY: rust-ndk-test rust-ndk-audit rust-ndk-check
rust-ndk-test:
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) $(RUST_NDK_PACKAGES)
rust-ndk-audit:
	# Rustdoc resolves links to other crates only once their HTML is available.
	RUSTDOCFLAGS="$(RUSTDOCFLAGS) -Dwarnings" $(CARGO) doc --locked --no-deps --manifest-path $(RUST_MANIFEST) $(RUST_NDK_LIBS)
	RUSTDOCFLAGS="$(RUSTDOCFLAGS) -Dwarnings" $(CARGO) doc --locked --no-deps --manifest-path $(RUST_MANIFEST) -p shiraz-ndk
	python3 scripts/check_rust_ndk.py --cargo "$(CARGO)" --manifest "$(RUST_MANIFEST)" --docs
rust-ndk-check: rust-ndk-test rust-ndk-audit
	$(CARGO) fmt --manifest-path $(RUST_MANIFEST) $(RUST_NDK_PACKAGES) -- --check
	$(CARGO) clippy --locked --manifest-path $(RUST_MANIFEST) $(RUST_NDK_PACKAGES) --all-targets -- -D warnings

.PHONY: rust-build rust-release rust-check rust-clippy rust-fmt rust-test rust-wasm-check rust-parity rust-e2e rust-warm-pool rust-android-fonts rust-android-process
rust-build:
	$(CARGO) build --locked --manifest-path $(RUST_MANIFEST) --workspace
rust-release:
	$(CARGO) build --locked --manifest-path $(RUST_MANIFEST) --workspace --release

# Use Cargo's separate build directory so cleanup never touches final outputs,
# the developer's incremental cache, or another concurrent build.
.PHONY: rust-build-clean rust-release-clean
rust-build-clean rust-release-clean:
	@set -eu; mkdir -p build; \
	scratch=$$(mktemp -d "$$PWD/build/rust-cargo.XXXXXXXX"); \
	trap 'rm -rf -- "$$scratch"' EXIT; \
	trap 'exit 1' HUP INT TERM; \
	CARGO_BUILD_BUILD_DIR="$$scratch" $(MAKE) $(@:-clean=)

rust-check:
	$(CARGO) check --locked --manifest-path $(RUST_MANIFEST) --workspace --all-targets
rust-clippy:
	$(CARGO) clippy --locked --manifest-path $(RUST_MANIFEST) --workspace --all-targets -- -D warnings
rust-fmt:
	$(CARGO) fmt --manifest-path $(RUST_MANIFEST) --all -- --check
rust-test:
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) --workspace --no-fail-fast -- --test-threads=1

# Exercise both supported Unix transports without a running ART installation.
.PHONY: rust-ipc-check
rust-ipc-check:
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) -p shiraz-art --lib --test art_tests standby_
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) -p shiraz-daemon --test daemon_tests resource_attach -- --test-threads=1

# These integration checks need host dependencies outside a Cargo checkout.
.PHONY: rust-sdk-check rust-platforms-check rust-audio-check rust-broker-check
ifeq ($(shell uname -s),Linux)
check service-broker-art-smoke: rust-broker-check
rust-broker-check: runtime
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) -p shiraz-broker --test broker_art -- --ignored --nocapture
else
rust-broker-check:
	@echo 'rust-broker-check requires standalone Linux ART' >&2
	@exit 1
endif

rust-sdk-check: runtime apk-fixture
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) -p shiraz-art --lib managed_sdk -- --include-ignored --test-threads=1
rust-platforms-check:
	@test -n "$$ANDROID_HOME" || { echo 'Set ANDROID_HOME to an Android SDK with platforms 27 through 33.' >&2; exit 1; }
	@for sdk in 27 28 29 30 31 32 33; do \
		jar="$$ANDROID_HOME/platforms/android-$$sdk/android.jar"; \
		test -f "$$jar" || { echo "Missing $$jar" >&2; exit 1; }; \
	done
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) -p shiraz-art --lib sdk_resources -- --include-ignored
rust-audio-check:
	python3 scripts/pipewire_smoke.py

rust-wasm-check:
	$(CARGO) check --locked --manifest-path $(RUST_MANIFEST) --target $(WASM_TARGET) -p shiraz-builder-wasm
	$(CARGO) check --locked --manifest-path $(RUST_MANIFEST) --target wasm32-unknown-unknown -p shiraz-types -p shiraz-wire -p shiraz-apk -p shiraz-verify -p shiraz-ostree -p shiraz-ndk
	$(CARGO) check --locked --manifest-path $(RUST_MANIFEST) --target wasm32-unknown-unknown -p shiraz-pkg
	$(CARGO) check --locked --manifest-path $(RUST_MANIFEST) --target wasm32-unknown-unknown --no-default-features -p shiraz-fdroid
# Historical comparisons require Git history and are separate from product tests.
.PHONY: rust-reference-e2e
rust-parity:
	CARGO_TARGET_DIR="$(PRODUCT_TARGET)" SHIRAZ_RUST_PROFILE=$(RUST_PROFILE) python3 rust/tests/reference.py parity
rust-reference-e2e: cli
	CARGO_TARGET_DIR="$(PRODUCT_TARGET)" SHIRAZ_RUST_PROFILE=$(RUST_PROFILE) python3 rust/tests/reference.py e2e --tier all --verbose
rust-e2e: web build-tools builder-js-test $(if $(filter Linux,$(shell uname -s)),rust-launch-bridges)
	python3 -m unittest discover -s tests -p test_rust_products.py -v
	python3 -m unittest discover -s tests -p test_wasm_manifest_parity.py -v
rust-warm-pool:
	$(CARGO) build --locked --manifest-path $(RUST_MANIFEST) -p shiraz-warm-pool-jni
rust-android-fonts:
	$(CARGO) build --locked --manifest-path $(RUST_MANIFEST) -p shiraz-android-fonts
rust-android-process:
	$(CARGO) build --locked --manifest-path $(RUST_MANIFEST) -p shiraz-android-process

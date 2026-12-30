# SPDX-License-Identifier: GPL-3.0-only
# All installed tools are siblings. Cargo may keep its build cache elsewhere.
RUST_PROFILE ?= release
ifneq ($(RUST_PROFILE),release)
ifneq ($(RUST_PROFILE),debug)
$(error RUST_PROFILE must be debug or release)
endif
endif
# Make's abspath treats spaces as filename separators. Keep the path intact
# and anchor relative paths here, even for test tools that run under rust/.
PRODUCT_TARGET := $(or $(CARGO_TARGET_DIR),rust/target)
ifeq ($(filter /%,$(firstword $(PRODUCT_TARGET))),)
PRODUCT_TARGET := $(CURDIR)/$(PRODUCT_TARGET)
endif
PRODUCT_DIR := $(PRODUCT_TARGET)/$(RUST_PROFILE)
PRODUCT_BUILD = $(CARGO) build --locked --manifest-path "$(RUST_MANIFEST)" --target-dir "$(PRODUCT_TARGET)" $(if $(filter release,$(RUST_PROFILE)),--release)
CLI_TOOLS := shiraz-cli shiraz-daemon $(if $(filter Linux,$(shell uname -s)),shiraz-sandbox-exec)
WEB_LISTEN ?= 127.0.0.1:8080
WASM_TARGET := wasm32-unknown-unknown

.PHONY: runtime products build-tools cli web web-run web-check web-apk-check browser-fixture browser-site-check builder builder-check builder-js-test builder-apk-check
products: web builder build-tools

# Common commands that don't require ART to discover.
.PHONY: help doctor products-check startup-benchmark
help:
	@printf '%s\n' \
		'make doctor          Check the product build environment' \
		'make products        Build the CLI, web server, WASM and source tools' \
		'make cli             Build the CLI and its companion processes' \
		'make plan APK=...    Inspect an APK and write build/app-plan.json' \
		'make runtime         Build the native runtime after preparing ART' \
		'make rust-digitalis-proxies  Stage the optional ARM64 bridge extensions' \
		'make run APK=...     Launch a trusted APK with the Rust CLI' \
		'make startup-benchmark APK=...  Measure cold, cached and resident launches' \
		'make web-run         Start Shiraz Web on $(WEB_LISTEN)' \
		'make browser-bases   Package existing fixture stages for the browser' \
		'make browser-runtime Build the arm64 browser disk from a staged AppDir' \
		'make browser-site    Package both architectures with the built website' \
		'make builder         Compile the browser assembler to WebAssembly' \
		'make builder-apk-check APK=...  Compare CLI and WebAssembly metadata on a local APK' \
		'make landing-dev     Serve the site after npm ci --prefix landing' \
		'make rust-doc        Generate and check the Rust workspace documentation' \
		'make products-check  Check the CLI, WebRTC, site and browser builder' \
		'make launcher-check  Build and test the SwiftUI launcher on macOS 27' \
		'make rust-broker-check  Test the Android service client against the Rust broker on Linux' \
		'make rust-sdk-check  Exercise SDKs 27, 32 and 33 in standalone ART on Linux' \
		'make rust-platforms-check  Import SDK 27 through 33 from ANDROID_HOME' \
		'make rust-audio-check  Record a generated tone on a private PipeWire server' \
		'make check           Run the complete local runtime checks' \
		'Use RUST_PROFILE=debug for faster native development. See docs/RUST.md.'

doctor:
	@set -e; $(CARGO) --version; rustc --version; \
	libdir=$$(rustc --target $(WASM_TARGET) --print target-libdir); \
	if ! test -d "$$libdir"; then \
		echo 'Install the WASM standard library with rustup target add $(WASM_TARGET)' >&2; exit 1; \
	fi; \
	$(CARGO) metadata --locked --format-version 1 --no-deps --manifest-path "$(RUST_MANIFEST)" >/dev/null; \
	node --version; python3 --version; \
	if ! "$(or $(SHIRAZ_FFMPEG),ffmpeg)" -hide_banner -encoders 2>/dev/null | grep -qw libvpx; then \
		echo 'Optional for streaming - install FFmpeg with libvpx or set SHIRAZ_FFMPEG.'; \
	fi; \
	if ! test -x landing/node_modules/.bin/playwright; then \
		echo 'For website and browser tests run npm ci --prefix landing and install Playwright Chromium.'; \
	fi; \
	echo "Native profile $(RUST_PROFILE), Cargo output $(PRODUCT_DIR)"; \
	echo 'See docs/DEVELOPMENT.md for the separate ART and native build prerequisites.'

products-check: rust-e2e rust-cmd-check rust-wasm-check builder-check web-check landing-check

startup-benchmark: runtime
	@test -f "$(APK)" || { echo 'Usage: make startup-benchmark APK=/path/to/app.apk [ARGS="--headless --runs 5"]' >&2; exit 1; }
	python3 scripts/benchmark_startup.py --apk "$(APK)" $(ARGS)

# Source-only adapters for Java generation and integration fixtures.
build-tools:
	$(PRODUCT_BUILD) -p shiraz-build
	@mkdir -p build/bin
	install -m755 "$(PRODUCT_DIR)/shiraz-build" build/bin/shiraz-build

ifeq ($(shell uname -s),Darwin)
runtime: cli macos-runtime-libs macos-framework macos-framework-resources
else
build: cli
runtime: build framework framework-resources
endif

cli:
	$(PRODUCT_BUILD) $(addprefix -p ,$(CLI_TOOLS))
	@set -e; mkdir -p build/bin; for name in $(CLI_TOOLS); do \
		install -m755 "$(PRODUCT_DIR)/$$name" "build/bin/$$name"; \
	done

web: cli
	$(PRODUCT_BUILD) -p shiraz-web
	install -m755 "$(PRODUCT_DIR)/shiraz-web" build/bin/shiraz-web

web-check: web
	$(CARGO) test --locked --manifest-path "$(RUST_MANIFEST)" -p shiraz-web
	node --test landing/scripts/web.test.mjs

browser-fixture: cli
	python3 scripts/build_macos_fixture.py --fixture browser

# The site job can reuse a fixture produced by the Linux build host.
browser-site-check:
	@test -f build/browser-apk/tap.apk || { echo 'Build the sample with make browser-fixture'; exit 1; }
	@test -f build/pages-site/release.json || { echo 'Prepare the release with make browser-site'; exit 1; }
	node landing/scripts/runner-smoke.mjs build/pages-site build/browser-apk/tap.apk

web-apk-check: web runtime browser-fixture
	SHIRAZ_TEST_WEB_APK="$(CURDIR)/build/browser-apk/tap.apk" node --test landing/scripts/web.test.mjs

web-run: web runtime
	./build/bin/shiraz-web --root "$(CURDIR)" --listen "$(WEB_LISTEN)" $(if $(APK),--apk "$(APK)")

# The optional ARM64 bridge loads Rust extensions before the upstream
# proxies. The Rust libc adapter needs the original proxy to stay in place.
.PHONY: rust-digitalis-proxies
rust-digitalis-proxies: build/libjnigraphics.so build/libOpenSLES.so build/libGLESv2.so
	@test -f build/digitalis-host/libberberis_proxy_libc.so || { echo 'Run make runtime-digitalis first'; exit 1; }
	$(PRODUCT_BUILD) -p shiraz-digitalis-libc -p shiraz-digitalis-jnigraphics
	@mkdir -p build/digitalis-host/rust
	install -m755 "$(PRODUCT_DIR)/libberberis_proxy_libc.so" \
		"$(PRODUCT_DIR)/libberberis_proxy_libjnigraphics.so" build/digitalis-host/rust/

build/libGLESv2.so: build/libGLESv3.so
	ln -sfn libGLESv3.so $@

# A local build and a CI build produce exactly the same module. There is
# no generated JS shim or global runtime to install alongside the WASM.
builder:
	$(CARGO) build --locked --release --manifest-path "$(RUST_MANIFEST)" --target-dir "$(PRODUCT_TARGET)" \
		--target $(WASM_TARGET) -p shiraz-builder-wasm
	@mkdir -p build/builder
	install -m644 "$(PRODUCT_TARGET)/$(WASM_TARGET)/release/shiraz_builder_wasm.wasm" build/builder/shiraz-assemble.wasm

builder-check: builder-js-test
	$(CARGO) test --locked --manifest-path "$(RUST_MANIFEST)" -p shiraz-pkg -p shiraz-ostree -p shiraz-builder-wasm

builder-apk-check: builder cli
	@test -f "$(APK)" || { echo 'Usage: make builder-apk-check APK=/path/to/app.apk'; exit 1; }
	node landing/scripts/verify-apk.mjs "$(APK)"

builder-js-test: builder cli
	node --test landing/scripts/builder.test.mjs

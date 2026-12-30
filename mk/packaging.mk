# SPDX-License-Identifier: GPL-3.0-only
# Native Linux packages and reusable browser runtime bases.
.PHONY: appimage osmand-appimage appimage-launcher flatpak flatpak-smoke packaging-tools
packaging-tools:
	python3 scripts/bootstrap_patchelf.py
appimage osmand-appimage flatpak: packaging-tools
OSMAND_APK := context/apks/net.osmand.plus_$(if $(filter aarch64,$(HOST_ARCH)),541003,541002).apk
.PHONY: rust-framework-tool bundled-framework
rust-framework-tool:
	$(PRODUCT_BUILD) -p shiraz-art --bin shiraz-appimage-framework
	@mkdir -p build
	install -m755 "$(PRODUCT_DIR)/shiraz-appimage-framework" build/shiraz-appimage-framework

# Signed bundles cannot generate SDK overrides at launch. Stage the same
# framework as the Linux packagers without modifying the input jar.
BUNDLED_FRAMEWORK := build/bundled/shiraz-framework.jar
bundled-framework: rust-framework-tool $(if $(filter Darwin,$(shell uname -s)),macos-framework,framework)
	@set -eu; mkdir -p build/bundled; temp=$$(mktemp -d build/bundled/sdk.XXXXXXXX); \
	trap 'rm -rf -- "$$temp"' EXIT; \
	build/shiraz-appimage-framework build/shiraz-framework.jar "$$temp/framework.jar"; \
	mv -f "$$temp/framework.jar" "$(BUNDLED_FRAMEWORK)"

appimage-launcher: rust-framework-tool
	$(PRODUCT_BUILD) -p shiraz-appimage-run
	install -m755 "$(PRODUCT_DIR)/shiraz-appimage-run" build/shiraz-appimage-run
appimage: build framework appimage-launcher build/libEGL_shim.so
	@test -n "$(APK)" || { echo 'Usage: make appimage APK=/absolute/path/app.apk [NAME=Title] [AOT=0]'; exit 1; }
	python3 scripts/build_appimage.py --apk "$(APK)" $(if $(NAME),--name "$(NAME)",) $(if $(filter 0,$(AOT)),--no-aot,)
flatpak: build framework appimage-launcher build/libEGL_shim.so
	@test -n "$(APK)" || { echo 'Usage: make flatpak APK=/absolute/path/app.apk [NAME=Title] [APP_ID=id] [AOT=0] [NO_INTERNET=1]'; exit 1; }
	python3 scripts/build_flatpak.py --apk "$(APK)" $(if $(NAME),--name "$(NAME)",) $(if $(APP_ID),--app-id "$(APP_ID)",) $(if $(filter 0,$(AOT)),--no-aot,) $(if $(filter 1,$(NO_INTERNET)),--no-internet,)
osmand-appimage: build framework appimage-launcher build/libEGL_shim.so
	python3 scripts/build_appimage.py --apk "$(if $(APK),$(APK),$(OSMAND_APK))" $(if $(filter 0,$(AOT)),--no-aot,)

.PHONY: appimage-smoke
appimage-smoke:
	python3 scripts/appimage_smoke.py "$(if $(IMAGE),$(IMAGE),dist/OsmAnd-Shiraz-$(shell cat VERSION)-$(HOST_ARCH).AppImage)" $(if $(filter 1,$(AOT)),--require-aot,)
flatpak-smoke:
	@test -n "$(BUNDLE)" || { echo 'Usage: make flatpak-smoke BUNDLE=dist/App.flatpak [REQUIRE_RUN=1]'; exit 1; }
	python3 scripts/flatpak_smoke.py "$(BUNDLE)" $(if $(filter 1,$(REQUIRE_RUN)),--require-install --require-run,)

# Copyable Linux CLI. Keep the Cargo-only developer build independent of ART.
RUST_STANDALONE_TARGET := $(HOST_ARCH)-unknown-linux-musl
RUST_MUSL_CC := CC_$(subst -,_,$(RUST_STANDALONE_TARGET))
RUST_MUSL_LINKER := CARGO_TARGET_$(shell echo $(RUST_STANDALONE_TARGET) | tr 'a-z-' 'A-Z_')_LINKER
RUST_STANDALONE_DIR := $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR),rust/target)
.PHONY: rust-launch-bridges rust-standalone rust-standalone-bins rust-standalone-package rust-standalone-smoke rust-standalone-release
# ART is a host glibc process even when its launcher is a static musl binary.
# Android and ART expect stable, hyphenated library names in every distribution.
build/libshiraz-warm-pool.so build/libshiraz-android-process.so build/libshiraz-android-fonts.so: rust-launch-bridges
rust-launch-bridges:
	$(PRODUCT_BUILD) -p shiraz-android-process -p shiraz-android-fonts -p shiraz-warm-pool-jni
	@mkdir -p build
	install -m755 "$(PRODUCT_DIR)/libshiraz_android_process.so" build/libshiraz-android-process.so
	install -m755 "$(PRODUCT_DIR)/libshiraz_android_fonts.so" build/libshiraz-android-fonts.so
	install -m755 "$(PRODUCT_DIR)/libshiraz_warm_pool_jni.so" build/libshiraz-warm-pool.so

rust-standalone:
	$(MAKE) runtime-art
	$(MAKE) build framework ndk-build system-video build/libEGL_shiraz.so.1
	$(MAKE) rust-standalone-package

rust-standalone-bins rust-web-bin:
	@set -e; \
	compiler=$$(command -v musl-gcc || true); \
	if [ -z "$$compiler" ] && command -v zig >/dev/null; then \
		compiler="$(CURDIR)/scripts/zig_musl_cc.sh"; \
		export SHIRAZ_MUSL_ARCH="$(HOST_ARCH)"; \
		if [ "$(HOST_ARCH)" = aarch64 ]; then \
			export $(RUST_MUSL_LINKER)="$${$(RUST_MUSL_LINKER):-rust-lld}"; \
		fi; \
		export ZIG_GLOBAL_CACHE_DIR="$${ZIG_GLOBAL_CACHE_DIR:-$(abspath $(RUST_STANDALONE_DIR))/zig-cache}"; \
	fi; \
	if [ -n "$$compiler" ]; then \
		export $(RUST_MUSL_CC)="$${$(RUST_MUSL_CC):-$$compiler}"; \
		export $(RUST_MUSL_LINKER)="$${$(RUST_MUSL_LINKER):-$$compiler}"; \
	fi; \
	$(CARGO) build --manifest-path $(RUST_MANIFEST) --locked --release --bins \
		--target $(RUST_STANDALONE_TARGET) --target-dir "$(RUST_STANDALONE_DIR)" \
		$(if $(filter rust-web-bin,$@),-p shiraz-web,-p shiraz-cli -p shiraz-daemon -p shiraz-sandbox-exec -p shiraz-standalone)

rust-standalone-package: rust-standalone-bins rust-launch-bridges
	python3 scripts/build_standalone_cli.py --bin-dir "$(RUST_STANDALONE_DIR)/$(RUST_STANDALONE_TARGET)/release" \
		$(if $(filter yes,$(RUST_STANDALONE_RELEASE)),--release-manifest "$(RUST_MANIFEST)")

rust-standalone-release:
	$(MAKE) rust-standalone RUST_STANDALONE_RELEASE=yes
	$(MAKE) rust-standalone-smoke
	cd dist/rust-cli/bin && sha256sum --check shiraz.sha256

build/test-pipewire-capture: tests/native/pipewire_capture.cpp build/libshiraz-capture.so
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) $< -o $@ -Lbuild -lshiraz-capture

rust-standalone-smoke: cli $(if $(filter yes,$(TEST_PIPEWIRE)),build/test-pipewire-capture)
	python3 scripts/build_macos_fixture.py --fixture standalone
	$(CC) -shared -fPIC -nostdlib -Wl,-z,defs $(JNI_CFLAGS) tests/bionic_load.c -o build/standalone-apk/libshiraz-bionic-probe.so
	# Require Android libc so a host dlopen fallback cannot mask a broken guest loader.
	$(if $(wildcard .local/bin/patchelf),.local/bin/patchelf,patchelf) --add-needed libc.so build/standalone-apk/libshiraz-bionic-probe.so
	python3 scripts/standalone_smoke.py $(if $(filter yes,$(TEST_PIPEWIRE)),--pipewire-probe build/test-pipewire-capture) \
		$(if $(filter yes,$(TEST_HOSTED_USERNS)),--github-hosted-userns)

# Both binaries must come from this version. Deploy the self-contained CLI
# so the packaged service never needs a source checkout or an ART install.
WEB_ARCH = $(if $(filter aarch64,$(HOST_ARCH)),arm64,amd64)
WEB_BINARY = $(RUST_STANDALONE_DIR)/$(RUST_STANDALONE_TARGET)/release/shiraz-web
WEB_DEB = dist/shiraz-web_$(shell cat VERSION)-1_$(WEB_ARCH).deb
.PHONY: rust-web-bin web-deb web-deb-package
web-deb: rust-standalone-release
	$(MAKE) web-deb-package

web-deb-package: rust-web-bin build-tools
	@test "$$("$(WEB_BINARY)" --version)" = "shiraz-web $$(cat VERSION)"
	@test "$$(./dist/rust-cli/bin/shiraz --version)" = "Shiraz $$(cat VERSION)"
	python3 scripts/standalone_notices.py --output build/shiraz-web-notices.txt shiraz-web
	./build/bin/shiraz-build web-deb --web "$(WEB_BINARY)" --cli dist/rust-cli/bin/shiraz \
		--notices build/shiraz-web-notices.txt --output "$(WEB_DEB)"
	cd dist && sha256sum "$(notdir $(WEB_DEB))" > "$(notdir $(WEB_DEB)).sha256"

# Existing no-AOT stages from "make appimage" and "make flatpak".
# Default to the synthetic fixture built by the release workflow.
BROWSER_APPDIR ?= build/appimage/org.shiraz.fixture.AppDir
BROWSER_FLATPAK_STAGE ?= build/flatpak/io.github.spectre_oss.shiraz.org_shiraz_fixture.stage
BASE_SUFFIX := $(shell cat VERSION)-$(HOST_ARCH)
BROWSER_APPIMAGE := dist/Shiraz-Browser-Base-$(BASE_SUFFIX).AppImage
BROWSER_FLATPAK := dist/Shiraz-Flatpak-Base-$(BASE_SUFFIX).flatpak-base
BROWSER_RUNTIME ?= dist/Shiraz-Browser-Runtime-$(shell cat VERSION)-aarch64.erofs
BROWSER_AOT ?= 1
.PHONY: browser-bases browser-bases-check browser-runtime browser-site
# The browser guest runs arm64. Disk staging checks the launcher architecture
# and version even when using a prebuilt AppDir on another host.
browser-runtime:
	python3 scripts/make_browser_runtime.py $(if $(filter 1,$(BROWSER_AOT)),--with-aot) \
		"$(BROWSER_APPDIR)" "$(BROWSER_RUNTIME)"

# Combine staged artifacts from both architectures without rebuilding them.
browser-site:
	python3 scripts/bootstrap_builder_font.py
	python3 scripts/package_browser_site.py

browser-bases: build-tools builder
	@test -x "$(BROWSER_APPDIR)/AppRun" && test -x "$(BROWSER_FLATPAK_STAGE)/files/bin/shiraz-flatpak-run" || \
		{ echo 'Prepare no-AOT AppImage and Flatpak stages first. See docs/BUILDER.md.' >&2; exit 1; }
	python3 scripts/make_runtime_template.py "$(BROWSER_APPDIR)" build/runtime-template.tar.gz
	python3 scripts/make_browser_base.py build/runtime-template.tar.gz "$(BROWSER_APPIMAGE)"
	python3 scripts/make_flatpak_base.py "$(BROWSER_FLATPAK_STAGE)" "$(BROWSER_FLATPAK)"

# Allow testing the exact standalone release CLI as well as a local build.
BROWSER_CLI ?= ./bin/shiraz
browser-bases-check: apk-fixture builder $(if $(filter ./bin/shiraz,$(BROWSER_CLI)),cli)
	cd dist && sha256sum --check "$(notdir $(BROWSER_APPIMAGE)).sha256" "$(notdir $(BROWSER_FLATPAK)).sha256"
	@set -eu; out=$$(mktemp -d "$$PWD/build/browser-check.XXXXXXXX"); \
	trap 'rm -rf -- "$$out"' EXIT; \
	SHIRAZ_ARCH=$(HOST_ARCH) SHIRAZ_VERIFY_FLATPAK=1 SHIRAZ_APPIMAGE_OUT="$$out/wasm.AppImage" \
		SHIRAZ_FLATPAK_OUT="$$out/wasm.flatpak" \
		node --max-old-space-size=4096 landing/scripts/verify-kit.mjs; \
	"$(BROWSER_CLI)" pkg appimage --base "$(BROWSER_APPIMAGE)" --apk build/apk-fixture/fixture.apk --output "$$out/cli.AppImage"; \
	"$(BROWSER_CLI)" pkg flatpak --base "$(BROWSER_FLATPAK)" --apk build/apk-fixture/fixture.apk --output "$$out/cli.flatpak"; \
	cmp "$$out/cli.AppImage" "$$out/wasm.AppImage"; \
	cmp "$$out/cli.flatpak" "$$out/wasm.flatpak"; \
	APPIMAGE_EXTRACT_AND_RUN=1 "$$out/wasm.AppImage" --launcher-version | grep -Fx "Shiraz Rust AppImage launcher $$(cat VERSION)"; \
	APPIMAGE_EXTRACT_AND_RUN=1 "$$out/wasm.AppImage" --version | grep -Fx "Shiraz $$(cat VERSION) (org.shiraz.fixture)"; \
	python3 scripts/flatpak_smoke.py $(if $(filter yes,$(TEST_FLATPAK_INSTALL)),--require-install) \
		--app-id io.github.spectre_oss.shiraz.org_shiraz_fixture "$$out/wasm.flatpak"

# SPDX-License-Identifier: GPL-3.0-only
# SwiftUI launcher for macOS (macos/Launcher). Build output stays under build/.
.PHONY: launcher-test launcher-check launcher-app launcher-run macos-icons
# Ghost app icon for the launcher and for running APK host bundles.
macos-icons:
	macos/icons/make_icons.sh build/icons

# The launcher tests talk to the Rust host. No ART installation or external APK is needed.
launcher-test: cli
	mkdir -p build/launcher/fixtures
	python3 tests/package_fixtures.py build/launcher/fixtures
	SHIRAZ_ROOT="$(CURDIR)" SHIRAZ_LAUNCHER_TEST_APK="$(CURDIR)/build/launcher/fixtures/launcher.apk" \
		swift test --package-path macos/Launcher --scratch-path build/launcher/swiftpm-test

launcher-check: launcher-test launcher-app
	codesign --verify --strict "build/launcher/Shiraz Launcher.app"

launcher-app: cli
	macos/Launcher/bundle.sh build/launcher

launcher-run: launcher-app
	open "build/launcher/Shiraz Launcher.app"

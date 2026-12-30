# SPDX-License-Identifier: GPL-3.0-only
# The probe needs a working text UI before it can diagnose optional APIs.
.PHONY: api-probe-run api-probe-ready api-probe-smoke
ifeq ($(shell uname -s),Darwin)
api-probe-ready: api-probe-apk runtime macos-graphics-libs
else
api-probe-ready: api-probe-apk runtime
endif

api-probe-run: api-probe-ready
	./bin/shiraz run build/android-api-probe/api-probe-unsigned.apk

api-probe-smoke: api-probe-ready
	SDL_VIDEODRIVER=dummy SDL_RENDER_DRIVER=software ./bin/shiraz run build/android-api-probe/api-probe-unsigned.apk --frames 3 --width 360 --height 640 --snapshot build/android-api-probe/smoke-portrait.ppm --timeout 60
	SDL_VIDEODRIVER=dummy SDL_RENDER_DRIVER=software ./bin/shiraz run build/android-api-probe/api-probe-unsigned.apk --frames 3 --width 640 --height 360 --snapshot build/android-api-probe/smoke-landscape.ppm --timeout 60

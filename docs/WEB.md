# Shiraz Web

Shiraz Web runs an APK on a Linux host. The Rust server launches the
`shiraz-cli` executable beside it, streams the app surface over WebRTC and
forwards touch, mouse, Back, keyboard and Stop events over a data channel.
The browser uploads a selected APK to the host. For packaging an APK entirely
in the browser, use [Builder](BUILDER.md).

## Start from a checkout

Prepare the [native runtime](DEVELOPMENT.md#prepare-a-build-environment).
Install FFmpeg with the `libvpx` VP8 encoder on the host.

```sh
make web-run
# Or start with a trusted APK already selected
make web-run APK=/absolute/path/to/app.apk
```

Open <http://127.0.0.1:8080/>. The equivalent direct commands after
`make runtime` are as follows.

```sh
make web
./build/bin/shiraz-web --version
./build/bin/shiraz-web --root "$PWD" --listen 127.0.0.1:8080
```

`make web` installs both tools in `build/bin/`. The server requires its
sibling CLI for managed launches. It never searches the session directory
for a runner. `--root` selects an existing directory for the catalog and
writable session files. Keep it private. `make launcher` also starts the
web portal. Set `WEB_LISTEN=127.0.0.1:8081` to select another local port.
FFmpeg comes from `PATH` or the absolute path in `SHIRAZ_FFMPEG`.

## Debian package

Use `make web-deb` on Linux with the [standalone release prerequisites](../README.md#build-from-source-or-use-the-browser).
This builds the server, self-contained CLI and notices from the same
workspace. `make web-deb-package` reuses a prepared standalone release in
`dist/rust-cli/bin/`. For an amd64 package built locally, run the following
commands on the target machine.

```sh
sudo apt install ./dist/shiraz-web_$(cat VERSION)-1_amd64.deb
systemctl status shiraz-web
journalctl -u shiraz-web
```

The package installs `/usr/bin/shiraz-web`, `/usr/bin/shiraz-cli`, the
systemd unit and license notices. Debian supplies FFmpeg. On systemd hosts
the service runs under the `shiraz` account and listens on localhost.
The unit uses `/var/lib/shiraz-web` for persistent state and data,
`/var/cache/shiraz-web` for caches and `/run/shiraz-web` for transient
files. The standalone runtime unpacks on first use. Check available disk
space and the kernel's [sandbox support](../SECURITY.md) before launching.

An upgrade from an older package does not migrate files from `/opt/shiraz`.
Back up any existing app data before upgrading. Keep a single service on
the configured port.

## Sessions and access

- Managed mode runs one APK at a time for up to 30 minutes. Uploads are
  bounded to 256 MiB and checked for an Android manifest and `classes.dex`.
  Only use trusted APKs. The server removes the temporary upload directory
  when a session finishes. App data and run logs persist separately.
- Live logs stream over the control channel. The logs view can retrieve
  recent saved output after reconnecting. Treat logs and screen contents
  as private.
- Keep the listener on loopback. The server checks request origins.
  `SHIRAZ_WEB_TOKEN` or `--token` additionally requires a bearer token on
  uploads and catalog launches. The stock page does not prompt for one.
  This option does **not** protect viewing, input or logs. Remote deployments
  require access control for the entire service, HTTPS and a reachable
  WebRTC UDP path. The default service provides local access only.
- Each peer receives VP8 at 360 × 640 with a target of 30 frames per
  second. If the page loads but the stream stays blank, check the live
  logs, `ffmpeg -hide_banner -encoders` for `libvpx`, and whether the browser
  allows local WebRTC UDP. A working HTTP connection alone cannot carry
  the video.

## Attach an externally managed session

A supervisor can run the Rust CLI and give the viewer a private session
directory. Start the server with an existing directory.

```sh
./build/bin/shiraz-web --root "$PWD" --attach-session /path/to/session
```

| File | Supervisor responsibility |
| --- | --- |
| `input.txt` | Create before launch and set `SHIRAZ_LIVE_INPUT` to its path. The viewer appends commands. |
| `frame.ppm` | Set `SHIRAZ_PRESENT_SNAPSHOT` to this path for the 360 × 640 P6 RGB capture. |
| `active` | Refresh the file every five seconds while the app runs. Remove it on exit. |

A heartbeat older than 15 seconds disables input and clears the stream.
Allow the viewer to observe an inactive session before reusing the files.
Keep APKs, app data and private runtime logs out of the shared directory.
Uploads are disabled in this mode. Stop sends a close event to the app.
The supervisor owns process lifetime, sandboxing and timeouts.

Set optional runtime hints on the process that launches the app.
`SHIRAZ_KEYBOARD_POINTER=1` maps stationary clicks on keyboard-accessible
controls to focus and Enter. Text fields receive focus for typing. Leave
this unset for normal touch, dragging, long presses and multitouch.
`SHIRAZ_SCROLL_MEASURE_HINT=1` passes the existing viewport height into
unconstrained descendant measurements inside a `ScrollView`. It may affect
nested list layout and is disabled by default.

## Verification

```sh
npm ci --prefix landing
landing/node_modules/.bin/playwright install --only-shell chromium
make web-check
```

The test starts a temporary local server in attached mode, decodes two
known frames in Chromium and checks pointer and keyboard commands written
by the server. It requires Chromium's shared libraries and FFmpeg.
`SHIRAZ_TEST_CHROMIUM` can select a local test executable.
This transport test uses generated frames. On a prepared Linux host with
the normal sandbox available, run `make web-apk-check`. The second test
builds the tap APK from source, uploads it through the page, checks color
changes after a click and keyboard input, and stops the app. It uses
temporary app data.

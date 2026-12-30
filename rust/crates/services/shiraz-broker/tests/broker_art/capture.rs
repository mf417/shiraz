// SPDX-License-Identifier: GPL-3.0-only
//! Capture one frame through the packaged Android framework. A callback
//! already in progress must be able to query the real broker until it ends.
use std::fs;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use shiraz_apk::{application_metadata_for_apk, application_metadata_properties, inspect_apk_path};
use shiraz_broker::server::ServiceBroker;
use shiraz_registry::{EnrollOptions, StaticSignerVerifier};
use shiraz_types::Sha256;

use super::{
    Art, SIGNER_A, SIGNER_B, enroll_apk, runtime::checked, setup_registry,
    support::build_stored_zip,
};

pub fn exercise(art: &Art, rt: &tokio::runtime::Runtime) {
    let (dir, registry) = setup_registry();
    let dir = dir.path();
    let apk = dir.join("capture.apk");
    let manifest = br#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
        package="test.capture" android:versionCode="1">
        <uses-sdk android:minSdkVersion="21" android:targetSdkVersion="32"/>
        <application android:label="Capture">
          <activity android:name=".BrokerCaptureActivity" android:exported="true"/>
          <activity android:name=".BrokerCaptureActivity$Interactive" android:exported="true"/>
        </application>
    </manifest>"#;
    let dex = fs::read(art.dex()).unwrap();
    fs::write(
        &apk,
        build_stored_zip(&[("AndroidManifest.xml", manifest), ("classes.dex", &dex)]),
    )
    .unwrap();
    let signer = StaticSignerVerifier::new(vec![Sha256::parse(SIGNER_A).unwrap()]).unwrap();
    let caller = registry
        .enroll_with(&apk, &signer, EnrollOptions::default())
        .unwrap();
    enroll_apk(&registry, dir, "test.peer", SIGNER_B, "<application/>", &[]);
    let broker = ServiceBroker::new(registry, rt.handle().clone());
    let data = dir.join("data");
    let props = dir.join("launch.properties");
    fs::create_dir(&data).unwrap();
    let report = inspect_apk_path(&apk, true).unwrap();
    let metadata = application_metadata_for_apk(&apk, &report.manifest, &data).unwrap();
    fs::write(&props, application_metadata_properties(&metadata)).unwrap();
    let launch = |name: &str, frames: &str| {
        let (channel, closed) = broker
            .open_application_session("test.capture", &caller.apk_sha256, "test.capture")
            .unwrap();
        let command = activity(art, dir, &channel, name, frames);
        (command, channel, closed)
    };
    let (mut batch, channel, closed) = launch("test.capture.BrokerCaptureActivity", "1");
    let output = checked(&mut batch);
    drop(channel);
    closed.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_capture(dir, &output);

    // Reopen the same package immediately. Interactive exit still has
    // the short deadline, so this same six-second callback must time out.
    let (mut window, channel, closed) =
        launch("test.capture.BrokerCaptureActivity$Interactive", "-1");
    let result = window.output().unwrap();
    let error = String::from_utf8_lossy(&result.stderr).replace('\0', "");
    assert_eq!(result.status.code(), Some(10), "{error}");
    assert!(
        error.contains("Guest HandlerThread shutdown timed out"),
        "{error}"
    );
    assert!(!String::from_utf8_lossy(&result.stdout).contains("SHIRAZ_RUNTIME_CLEANUP_COMPLETE"));
    drop(channel);
    closed.recv_timeout(Duration::from_secs(5)).unwrap();
    rt.block_on(broker.close()).unwrap();
    println!("ART_CAPTURE_BROKER_OK");
}

fn activity(
    art: &Art,
    dir: &Path,
    channel: &std::os::unix::net::UnixStream,
    name: &str,
    frames: &str,
) -> Command {
    let fd = channel.as_raw_fd();
    assert!(fd >= 3);
    let mut command = art.command();
    command
        .env("SHIRAZ_BROKER_FD", fd.to_string())
        .env("SDL_VIDEODRIVER", "dummy")
        .env("SDL_RENDER_DRIVER", "software")
        .env("XDG_CACHE_HOME", dir)
        .arg("shiraz.runtime.ActivityRunner")
        .args([
            "test.capture",
            "android.app.Application",
            name,
            "64",
            "64",
            frames,
        ])
        .arg(dir.join("data"))
        .arg(dir.join("capture.ppm"))
        .arg(dir.join("launch.properties"));
    // SAFETY: the owned channel stays open during spawn. Only the child's
    // descriptor is changed, using the async-signal-safe fcntl syscall.
    unsafe {
        command.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command
}

fn assert_capture(dir: &Path, output: &str) {
    let frame = fs::read(dir.join("capture.ppm")).unwrap();
    let rgb = frame
        .strip_prefix(b"P6\n64 64\n255\n")
        .expect("unexpected snapshot format");
    assert_eq!(rgb.len(), 64 * 64 * 3);
    let center = (64 * 32 + 32) * 3;
    assert_eq!(&rgb[center..center + 3], &[0x19, 0x8c, 0xcc]);
    assert!(
        output.contains("SHIRAZ_BROKER_CHANNEL_ATTACHED"),
        "{output}"
    );
    let worker = output
        .find("ART_CAPTURE_WORKER_FINISHED")
        .expect("worker stopped early");
    let cleanup = output
        .find("SHIRAZ_RUNTIME_CLEANUP_COMPLETE")
        .expect("missing cleanup");
    assert!(worker < cleanup, "{output}");
}

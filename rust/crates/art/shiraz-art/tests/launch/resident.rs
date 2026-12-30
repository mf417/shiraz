// SPDX-License-Identifier: GPL-3.0-only
//! Exercise the public inspection and resident controls without a JVM.

use super::{BTreeMap, File, Path, RunActivityOptions, build_test_apk, fs};
use shiraz_art::{
    launch_input,
    resident::{Operation, Outcome, dispatch},
};
use shiraz_types::{
    android::SdkLevel,
    window::{Action, Request},
};
use std::time::{Duration, Instant};

fn launch(root: &Path) -> RunActivityOptions {
    let apk = root.join("base.apk");
    build_test_apk(&apk, "test.app", &[]);
    fs::create_dir(root.join("build")).unwrap();
    fs::write(root.join("build/libshiraz-warm-pool.so"), []).unwrap();
    let env = BTreeMap::from([
        (
            "XDG_RUNTIME_DIR".into(),
            root.join("runtime").display().to_string(),
        ),
        (
            "XDG_CACHE_HOME".into(),
            root.join("cache").display().to_string(),
        ),
        ("SHIRAZ_FAST_INSPECT".into(), "1".into()),
        (SdkLevel::ENV.into(), "32".into()),
    ]);
    let (report, staged) = launch_input::inspect(&apk, &env).unwrap();
    assert!(staged.is_some());
    let mut opts = RunActivityOptions::for_launcher(root.into(), root.into(), apk, report);
    opts.sandbox = true;
    opts.environ = env;
    opts
}

#[test]
fn inspection_cache_rejects_replaced_apks_and_respects_opt_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut opts = launch(dir.path());
    let (cached, staged) = launch_input::inspect(&opts.apk, &opts.environ).unwrap();
    assert!(staged.is_none());
    assert_eq!(cached, opts.report);
    let other = dir.path().join("replacement.apk");
    build_test_apk(&other, "test.alt", &[]);
    fs::rename(&other, &opts.apk).unwrap();
    let (changed, staged) = launch_input::inspect(&opts.apk, &opts.environ).unwrap();
    assert!(staged.is_some());
    assert_eq!(changed.manifest.package, "test.alt");
    assert_ne!(changed.apk_sha256, cached.apk_sha256);
    opts.environ
        .insert("SHIRAZ_FAST_INSPECT".into(), "0".into());
    assert!(
        launch_input::inspect(&opts.apk, &opts.environ)
            .unwrap()
            .1
            .is_some()
    );
    fs::write(&opts.apk, b"not an APK").unwrap();
    assert!(launch_input::inspect(&opts.apk, &opts.environ).is_err());
}

#[test]
fn window_identity_isolates_sdk_display_profile_permissions_and_split_replacements() {
    let dir = tempfile::tempdir().unwrap();
    let mut opts = launch(dir.path());
    let split = dir.path().join("split.apk");
    fs::write(&split, b"test").unwrap();
    opts.native_split = Some(split.clone());
    let status = |opts: &RunActivityOptions| match dispatch(opts, Some(Operation::Status)).unwrap()
    {
        Outcome::Complete(state) => state,
        _ => panic!("a status query cannot start a process"),
    };
    opts.environ
        .insert("SHIRAZ_REUSE_WINDOWS".into(), "0".into());
    assert!(matches!(dispatch(&opts, None).unwrap(), Outcome::Cold));
    opts.environ.remove("SHIRAZ_REUSE_WINDOWS");
    assert_eq!(status(&opts), "stopped");
    let session = dispatch(&opts, Some(Operation::Prepare)).unwrap();
    assert!(matches!(session, Outcome::Launch(_)));
    opts.environ
        .insert("SHIRAZ_REQUEST_US".into(), "456".into());
    assert_eq!(status(&opts), "pending");
    for (name, value) in [
        (SdkLevel::ENV, "27"),
        ("SHIRAZ_DATA_ROOT", "other"),
        ("WAYLAND_DISPLAY", "wayland-7"),
        ("SHIRAZ_DIGITALIS_GUEST_SYSTEM", "arm64"),
    ] {
        let saved = opts.environ.clone();
        opts.environ.insert(name.into(), value.into());
        assert_eq!(status(&opts), "stopped");
        opts.environ = saved;
    }
    opts.allow_network = false;
    assert_eq!(status(&opts), "stopped");
    opts.allow_network = true;
    opts.width += 1;
    assert_eq!(status(&opts), "stopped");
    opts.width -= 1;
    assert_eq!(status(&opts), "pending");
    let new = dir.path().join("other.apk");
    fs::write(&new, b"test").unwrap();
    fs::rename(new, split).unwrap();
    assert_eq!(status(&opts), "stopped");
}

#[test]
fn installed_bridge_supports_spaced_paths_for_ordinary_and_explicit_reuse() {
    let dir = tempfile::Builder::new()
        .prefix("with spaces ")
        .tempdir()
        .unwrap();
    let opts = launch(dir.path());
    for operation in [None, Some(Operation::Prepare)] {
        assert!(matches!(
            dispatch(&opts, operation).unwrap(),
            Outcome::Launch(_)
        ));
    }
}

#[test]
fn ordinary_launch_does_not_require_a_preload_compatible_root() {
    let dir = tempfile::Builder::new()
        .prefix("with:colon")
        .tempdir()
        .unwrap();
    let opts = launch(dir.path());
    assert!(matches!(dispatch(&opts, None).unwrap(), Outcome::Cold));
    assert!(dispatch(&opts, Some(Operation::Prepare)).is_err());
}

#[test]
fn same_action_needs_a_new_ack_and_a_dead_owner_cannot_be_reused() {
    let dir = tempfile::tempdir().unwrap();
    let opts = launch(dir.path());
    let session = dispatch(&opts, None).unwrap();
    assert!(matches!(session, Outcome::Launch(_)));
    let runtime = dir.path().join("runtime/shiraz-windows");
    let request = runtime
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().unwrap() == "request")
        .unwrap();
    let reply = request.with_extension("reply");
    let rx = File::open(&request).unwrap();
    let tx = File::options().write(true).open(&reply).unwrap();
    let first = Request::read(&rx).unwrap();
    assert_eq!(first, Request::first(Action::Show));
    first.write(&tx).unwrap();
    assert!(matches!(
        dispatch(&opts, Some(Operation::Status)).unwrap(),
        Outcome::Complete("presented")
    ));
    std::thread::scope(|scope| {
        let caller = scope.spawn(|| dispatch(&opts, None));
        let start = Instant::now();
        while Request::read(&rx).unwrap() == first {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::yield_now();
        }
        let next = Request::read(&rx).unwrap();
        assert_eq!(next, first.next(Action::Show));
        assert!(matches!(
            dispatch(&opts, Some(Operation::Status)).unwrap(),
            Outcome::Complete("pending")
        ));
        assert!(dispatch(&opts, Some(Operation::Hide)).is_err());
        next.write(&tx).unwrap();
        assert!(matches!(
            caller.join().unwrap().unwrap(),
            Outcome::Complete("presented")
        ));
    });
    drop(session);
    assert!(!request.exists() && !reply.exists());
    assert!(dispatch(&opts, Some(Operation::Stop)).is_err());
    assert!(matches!(dispatch(&opts, None).unwrap(), Outcome::Launch(_)));
}

#[test]
fn installation_primes_worker_caches_only_for_verified_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let opts = launch(root);
    super::framework::write(root);
    let apk = root.join("installed.apk");
    let Some(abi) = shiraz_platform::abi::native_abi(None) else {
        return;
    };
    let entry = format!("lib/{}/libfixture.so", abi.as_str());
    let elf = super::minimal_elf64_et_dyn(abi.elf_machine());
    build_test_apk(&apk, "test.app", &[(&entry, &elf, None)]);
    let report = shiraz_apk::inspect_apk_path(&apk, true).unwrap();
    let prepare = || {
        launch_input::prepare_installed(
            root,
            &apk,
            &report.apk_sha256,
            &report,
            &opts.environ,
            SdkLevel::default(),
        )
    };
    prepare().unwrap();
    let (cached, staged) = launch_input::inspect(&apk, &opts.environ).unwrap();
    assert!(staged.is_none());
    assert_eq!(cached.apk_sha256, report.apk_sha256);
    assert_eq!(cached.manifest, report.manifest);
    assert_eq!(cached.native_abis, report.native_abis);
    assert!(cached.native_libraries.is_empty());
    let cache = root.join("cache/shiraz");
    let sdk = cache.join(format!("sdk/sdk-{}.bin", SdkLevel::default()));
    assert!(sdk.is_file());
    fs::remove_file(&sdk).unwrap();
    prepare().unwrap();
    assert!(sdk.is_file());
    let slot = fs::read_dir(cache.join("installed-native"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read(slot.join("libs/libfixture.so")).unwrap(), elf);
    build_test_apk(&apk, "test.other", &[]);
    assert!(prepare().is_err());
    let (changed, staged) = launch_input::inspect(&apk, &opts.environ).unwrap();
    assert!(staged.is_some());
    assert_eq!(changed.manifest.package, "test.other");
}

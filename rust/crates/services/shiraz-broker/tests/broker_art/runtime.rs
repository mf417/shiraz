// SPDX-License-Identifier: GPL-3.0-only
//! Run the framework client with a single inherited socket. The real Rust
//! broker stays in the test process and the child sees only synthetic data.

use std::env::join_paths;
use std::fs;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use shiraz_art::art_command::{JARS, RuntimeInputs, runtime_inputs};
use shiraz_types::HostOs;
use tempfile::TempDir;

const SOURCES: &[&str] = &[
    "AbstractAuthenticatorSmoke",
    "AccountFutureSmoke",
    "AccountListenersSmoke",
    "AuthenticatorActivitySmoke",
    "AuthenticatorEndpointSmoke",
    "ActivityLaunchTransportSmoke",
    "AuthenticatorAdmissionSmoke",
    "AuthenticatorRequestTransportSmoke",
    "AuthenticatorResponseTransportSmoke",
    "BrokerCaptureActivity",
    "HandlerShutdownSmoke",
    "JobBrokerSmoke",
    "ServiceBrokerClientSmoke",
    "ServiceBrokerDescriptorSmoke",
    "ServiceBrokerReplySmoke",
    "SyncDiscoveryApiSmoke",
];

pub struct Art {
    work: TempDir,
    runtime: RuntimeInputs,
    host: PathBuf,
    root: PathBuf,
}

pub fn checked(command: &mut Command) -> String {
    let output = command.output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{command:?} exited {}\n{stdout}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr).replace('\0', "")
    );
    stdout.into_owned()
}

impl Art {
    pub fn build() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../..")
            .canonicalize()
            .unwrap();
        let art = root.join("context/art_standalone/out/host");
        let host = art.join("linux-x86");
        let runtime = runtime_inputs(HostOs::Linux, &root, &host, "interpreter").unwrap();
        let work = tempfile::tempdir().unwrap();
        let classes = work.path().join("classes");
        fs::create_dir(&classes).unwrap();
        let core =
            art.join("common/obj/JAVA_LIBRARIES/core-libart-hostdex_intermediates/classes.jar");
        let cp = join_paths([root.join("build/framework/classes"), core]).unwrap();
        checked(
            Command::new("javac")
                .args(["--release", "8", "-cp"])
                .arg(cp)
                .arg("-d")
                .arg(&classes)
                .args(
                    SOURCES
                        .iter()
                        .map(|name| root.join(format!("tests/java/{name}.java"))),
                ),
        );
        let dex = work.path().join("client.dex");
        checked(
            Command::new(host.join("bin/dx"))
                .args(["--dex", "--min-sdk-version=27"])
                .arg(format!("--output={}", dex.display()))
                .arg(&classes),
        );
        let jar = work.path().join("shiraz-framework.jar");
        fs::write(
            &jar,
            shiraz_art::bundle_framework(&runtime.framework).unwrap(),
        )
        .unwrap();
        Self {
            work,
            runtime,
            host,
            root,
        }
    }

    pub fn dex(&self) -> PathBuf {
        self.work.path().join("client.dex")
    }

    pub fn command(&self) -> Command {
        let Self {
            work,
            runtime,
            host,
            root,
        } = self;
        let boot = join_paths(JARS.iter().map(|j| host.join("framework").join(j))).unwrap();
        let native = root.join("build");
        let libs = join_paths([host.join("lib64"), root.join(".local/lib"), native]).unwrap();
        let mut command = Command::new("timeout");
        command
            .args(["--kill-after=3", "30"])
            .arg(&runtime.vm)
            .arg(format!("-Xbootclasspath:{}", boot.to_string_lossy()))
            .args([
                "-Xcheck:jni",
                "-Xusejit:false",
                "-Xint",
                "-Xnoimage-dex2oat",
            ])
            .arg(format!("-Djava.library.path={}", libs.to_string_lossy()))
            .arg(format!(
                "-Dshiraz.frameworkResources={}",
                runtime.framework_resources.display()
            ))
            .arg("-cp")
            .arg(join_paths([work.path().join("shiraz-framework.jar"), self.dex()]).unwrap())
            .current_dir(work.path())
            .env_clear()
            .env("HOME", work.path())
            .env("ANDROID_DATA", work.path())
            .env("ANDROID_ROOT", host)
            .env("LD_LIBRARY_PATH", libs)
            .env("BOOTCLASSPATH", boot);
        command
    }

    pub fn run(&self, channel: UnixStream, main: &str, args: &[&str], markers: &[&str]) {
        // Let Command install the endpoint on descriptor zero. No other
        // descriptors need to have their close-on-exec flag cleared.
        let out = checked(
            self.command()
                .stdin(Stdio::from(OwnedFd::from(channel)))
                .arg(main)
                .args(args),
        );
        for marker in markers {
            assert!(
                out.lines().any(|line| line.starts_with(marker)),
                "missing {marker} in {out}"
            );
            println!("{marker}");
        }
    }
}

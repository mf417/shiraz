// SPDX-License-Identifier: GPL-3.0-only
//! Build the two low-level fixture commands which inject a test JNI library
//! or pass an owned service descriptor. Never execute a command here.

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};
use shiraz_art::art_command::{
    LaunchCommandSpec, art_execution_options, launch_command, runtime_inputs,
};
use shiraz_platform::abi::{HostOs, host_out_dir};
use shiraz_types::LogLevel;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    root: PathBuf,
    environ: BTreeMap<String, String>,
    apk: PathBuf,
    work: PathBuf,
    data: PathBuf,
    app_lib: PathBuf,
    metadata: PathBuf,
    package: String,
    app: String,
    activity: String,
    width: u32,
    height: u32,
    frames: Option<u32>,
    guest_bridge: Option<PathBuf>,
    overlay: Option<PathBuf>,
    service_fd: Option<i32>,
}

pub fn prepare() -> super::Result<Value> {
    let probe: Probe = serde_json::from_reader(io::stdin().take(4 << 20))?;
    let system = HostOs::current().ok_or("unsupported host OS")?;
    let host = host_out_dir(Some(&probe.root.join("context/art_standalone")), system);
    let inputs = runtime_inputs(system, &probe.root, &host, "interpreter")?;
    for path in &inputs.required {
        if !path.is_file() {
            return Err(format!("Missing required runtime input {}", path.display()).into());
        }
    }
    let runtime = json!([inputs.vm, inputs.framework, inputs.framework_resources]);
    let classpath = std::env::join_paths(
        probe
            .overlay
            .into_iter()
            .chain([inputs.framework, probe.apk]),
    )?;
    let spec = LaunchCommandSpec {
        system,
        root: probe.root,
        host,
        environ: probe.environ,
        vm: inputs.vm,
        classpath: classpath.into_string().map_err(|_| "invalid classpath")?,
        framework_resources: inputs.framework_resources,
        work: probe.work,
        data: probe.data,
        app_lib: probe.app_lib,
        metadata: probe.metadata,
        service_process: probe.service_fd.map(|_| probe.package.clone()),
        service_fd: probe.service_fd,
        package: probe.package,
        app: probe.app,
        activity: probe.activity,
        width: probe.width,
        height: probe.height,
        frames: probe.frames,
        log_level: if probe.service_fd.is_some() {
            LogLevel::Info
        } else {
            LogLevel::Warn
        },
        execution_options: art_execution_options("interpreter")?,
        version: include_str!("../../../../VERSION").trim().to_owned(),
        guest_bridge: probe.guest_bridge,
        gles: false,
        ..Default::default()
    };
    let (argv, env) = launch_command(&spec)?;
    Ok(json!([argv, env, runtime]))
}

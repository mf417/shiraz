// SPDX-License-Identifier: GPL-3.0-only
//! Static APK inspection, planning, icon, label, and metadata subcommands.

use std::io::Write;
use std::path::{Path, PathBuf};

use clap::Args;
use serde_json::{Value, json};
use shiraz_apk::{
    ApkReport, application_metadata_properties, extract_icon, inspect_apk_path,
    registry_metadata_for_apk,
};
use shiraz_platform::lock::atomic_write_private;
use shiraz_platform::paths::resolve_non_strict;
use shiraz_types::android::API_LEVEL;

use crate::commands::{CliError, CliResult, resolve_shiraz_paths};

#[derive(Debug, Args)]
pub struct InspectArgs {
    #[command(flatten)]
    pub sdk: super::SdkOptions,
    #[command(flatten)]
    pub splits: super::SplitOptions,
    pub apk: PathBuf,
}

#[derive(Debug, Args)]
pub struct PlanArgs {
    #[command(flatten)]
    pub inspection: InspectArgs,
    #[arg(
        long,
        help = "File under build/, dist/ or context/, or - for standard output"
    )]
    pub output: PathBuf,
}

#[derive(Debug, Args)]
pub struct IconArgs {
    pub apk: PathBuf,
    #[arg(long, help = "Receives icon.json and the unchanged icon image files")]
    pub output_dir: PathBuf,
}

#[derive(Debug, Args)]
pub struct LabelArgs {
    pub apk: PathBuf,
}

#[derive(Debug, Args)]
pub struct MetadataArgs {
    pub apk: PathBuf,
    #[arg(long, help = "Package name of the app that requested the installation")]
    pub installer: Option<String>,
}

/// Validates against `[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+` (`fdroid.PACKAGE`).
fn is_valid_fdroid_package(s: &str) -> bool {
    let mut parts = s.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    let fb = first.as_bytes();
    if fb.is_empty()
        || !fb[0].is_ascii_alphabetic()
        || !fb[1..]
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return false;
    }
    let mut count = 0usize;
    for part in parts {
        let pb = part.as_bytes();
        if pb.is_empty() || !pb.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_') {
            return false;
        }
        count += 1;
    }
    count >= 1
}

#[derive(serde::Serialize)]
struct Inspection {
    #[serde(flatten)]
    report: ApkReport,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    splits: Vec<shiraz_art::ConfigurationSplit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sdk: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    packaging: Option<Value>,
}

fn inspect(args: &InspectArgs) -> CliResult<Inspection> {
    let mut report = inspect_apk_path(&args.apk, true)?;
    let sdk = if let Some(sdk) = args.sdk.use_sdk {
        report.manifest =
            shiraz_apk::normalize_manifest_flags_for_sdk(&args.apk, &report.manifest, sdk)?;
        let minimum = report.manifest.min_sdk.as_deref();
        Some(json!({
            "selected": sdk.level(),
            "min_sdk_satisfied": sdk.supports(minimum),
            "managed_framework": sdk.level(),
            "managed_min_sdk_satisfied": sdk.supports(minimum)
        }))
    } else {
        None
    };
    let splits = shiraz_art::inspect_splits(
        &report,
        args.splits.native_split.as_deref(),
        &args.splits.resource_splits,
    )?;
    Ok(Inspection {
        report,
        splits,
        sdk,
        packaging: None,
    })
}

fn write_inspection(report: &Inspection, output: Option<PathBuf>) -> CliResult<i32> {
    if let Some(path) = output {
        let mut bytes = serde_json::to_vec_pretty(report)?;
        bytes.push(b'\n');
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        atomic_write_private(&path, &bytes)?;
    } else {
        let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
        serde_json::to_writer_pretty(&mut stdout, report)?;
        writeln!(stdout)?;
        stdout.flush()?;
    }
    Ok(0)
}

pub fn cmd_inspect(args: InspectArgs) -> CliResult<i32> {
    write_inspection(&inspect(&args)?, None)
}

fn plan_output(args: &PlanArgs) -> CliResult<Option<PathBuf>> {
    if args.output == Path::new("-") {
        return Ok(None);
    }
    let (root, _) = resolve_shiraz_paths();
    let output = resolve_non_strict(&args.output)?;

    let allowed_roots = ["build", "dist", "context"]
        .into_iter()
        .map(|name| resolve_non_strict(&root.join(name)).unwrap_or_else(|_| root.join(name)))
        .collect::<Vec<_>>();

    if !allowed_roots
        .iter()
        .any(|allowed| output.starts_with(allowed) && output != *allowed)
    {
        return Err(CliError::Message(
            "write generated plans under build/, dist/, or context/".to_owned(),
        ));
    }
    let splits = &args.inspection.splits;
    for input in std::iter::once(&args.inspection.apk)
        .chain(&splits.native_split)
        .chain(&splits.resource_splits)
    {
        if output == resolve_non_strict(input)? {
            return Err(CliError::Message(
                "output must not overwrite input APK".to_owned(),
            ));
        }
    }

    Ok(Some(output))
}

pub fn cmd_plan(args: PlanArgs) -> CliResult<i32> {
    let output = plan_output(&args)?;
    let mut plan = inspect(&args.inspection)?;
    plan.packaging = Some(if plan.splits.is_empty() {
        json!({
            "format": "AppImage, Flatpak or macOS sidecar ZIP",
            "bundled_api": API_LEVEL,
            "art_aot": "not compiled by plan",
            "tree_shaking": "disabled"
        })
    } else {
        json!({
            "supported": false,
            "reason": "Packaging requires a single APK. Use run to launch with configuration splits."
        })
    });
    write_inspection(&plan, output)
}

pub fn cmd_icon(args: IconArgs) -> CliResult<i32> {
    let record = extract_icon(&args.apk, &args.output_dir)?;
    print!("{}", record.to_canonical_json()?);
    Ok(0)
}

pub fn cmd_label(args: LabelArgs) -> CliResult<i32> {
    #[cfg(target_os = "linux")]
    let label = {
        let env = ["XDG_CACHE_HOME", "HOME", "SHIRAZ_FAST_INSPECT"]
            .into_iter()
            .filter_map(|k| std::env::var(k).ok().map(|value| (k.to_owned(), value)))
            .collect();
        shiraz_art::launch_input::display_label(&args.apk, &env)?
    };
    #[cfg(not(target_os = "linux"))]
    let label = shiraz_apk::resolve_label(&args.apk)?;
    println!("{}", serde_json::to_string(&json!({ "label": label }))?);
    Ok(0)
}

pub fn cmd_metadata(args: MetadataArgs) -> CliResult<i32> {
    if let Some(ref inst) = args.installer
        && !is_valid_fdroid_package(inst)
    {
        return Err(CliError::Message(
            "Invalid installer package name".to_owned(),
        ));
    }
    let (root, _) = resolve_shiraz_paths();
    let report = inspect_apk_path(&args.apk, true)?;
    let data_dir = shiraz_art::art_command::app_data_path(
        &root,
        &report.manifest.package,
        &super::current_env_map(),
    )?;
    let facts =
        registry_metadata_for_apk(&args.apk, &data_dir, &report, args.installer.as_deref())?;
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(application_metadata_properties(&facts).as_bytes())?;
    stdout.flush()?;
    Ok(0)
}

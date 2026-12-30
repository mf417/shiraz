// SPDX-License-Identifier: GPL-3.0-only
//! Native front end to the same package builders used by WebAssembly.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use serde_json::json;
use shiraz_pkg::appimage::{AppImageBuildOptions, build_appimage_from_base, rust_base_identity};
use shiraz_pkg::deb::{DebConfig, build_deb_file};
use shiraz_pkg::files::{read_input, write_package};
use shiraz_pkg::flatpak::{FlatpakBuildOptions, build_flatpak_from_base};
use shiraz_pkg::payload::{ApkPayload, build_launch_properties};
use shiraz_pkg::{MAX_APK_BYTES, MAX_BASE_BYTES, sha256_hex};

use crate::commands::{CliError, CliResult, read_shiraz_version, resolve_shiraz_paths};

#[derive(Debug, Args)]
pub struct PkgArgs {
    #[command(subcommand)]
    pub command: PkgCommand,
}

#[derive(Debug, Subcommand)]
pub enum PkgCommand {
    /// Validate the APK, select native libraries and emit launch metadata as JSON
    Prepare(PrepareArgs),
    /// Add an APK sidecar to a macOS base, preserving its signed app
    Macos(MacosArgs),
    /// Assemble a SHIRAZ01-tagged AppImage from a base image and APK
    Appimage(AppimageArgs),
    /// Assemble a single-file .flatpak bundle from a SHIRAZFP base and APK
    Flatpak(FlatpakArgs),
    /// Build a Debian .deb package archive containing a binary
    Deb(DebArgs),
}

#[derive(Debug, Args)]
pub struct PrepareArgs {
    #[arg(long)]
    pub apk: PathBuf,
    #[arg(long, default_value = std::env::consts::ARCH)]
    pub arch: String,
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    /// Check the APK minimum against this runtime SDK
    #[arg(long, default_value_t = u32::from(shiraz_types::android::API_LEVEL))]
    pub runtime_api: u32,
    /// Allow ARM64 guest libraries on an x86_64 host with Digitalis
    #[arg(long)]
    pub digitalis: bool,
    /// Mark this package as containing ahead-of-time compiled code
    #[arg(long)]
    pub aot: bool,
    /// Create a new directory containing only the selected .so files
    #[arg(long)]
    pub native_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct MacosArgs {
    #[arg(long)]
    pub base: PathBuf,
    #[arg(long)]
    pub apk: PathBuf,
    #[arg(long)]
    pub output: PathBuf,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long)]
    pub no_internet: bool,
    #[arg(long)]
    pub no_sandbox: bool,
}

#[derive(Debug, Args)]
pub struct AppimageArgs {
    #[arg(long, help = "Base AppImage binary")]
    pub base: PathBuf,
    #[arg(long, help = "Input Android APK file")]
    pub apk: PathBuf,
    #[arg(long, help = "Destination AppImage output path")]
    pub output: PathBuf,
    #[arg(
        long,
        help = "Enable Digitalis ARM64-on-x86_64 native bridge metadata and payload directory"
    )]
    pub digitalis: bool,
    #[arg(long, help = "Target architecture (default: bundled CPU)")]
    pub arch: Option<String>,
    #[arg(long, help = "Display name override")]
    pub name: Option<String>,
    #[arg(long, help = "Require this version in the Rust base")]
    pub version: Option<String>,
}

#[derive(Debug, Args)]
pub struct FlatpakArgs {
    #[arg(long, help = "Input SHIRAZFP base archive (.flatpak-base)")]
    pub base: PathBuf,
    #[arg(long, help = "Input Android APK file")]
    pub apk: PathBuf,
    #[arg(long, help = "Destination .flatpak output path")]
    pub output: PathBuf,
    #[arg(
        long,
        help = "Strip network; permission from generated Flatpak metadata"
    )]
    pub no_internet: bool,
    #[arg(long, help = "Allow Digitalis ARM64-on-x86_64 native bridge")]
    pub digitalis: bool,
    #[arg(long, help = "Reverse-DNS Flatpak App ID override")]
    pub app_id: Option<String>,
    #[arg(long, help = "Display name override")]
    pub name: Option<String>,
    #[arg(long, help = "Shiraz version string override")]
    pub version: Option<String>,
}

#[derive(Debug, Args)]
pub struct DebArgs {
    #[arg(long, help = "Debian package name")]
    pub package: String,
    #[arg(long, help = "Debian package version")]
    pub version: String,
    #[arg(long, help = "Debian architecture (e.g. amd64, arm64)")]
    pub arch: String,
    #[arg(long, help = "Path to executable binary packaged under /usr/bin/")]
    pub binary: PathBuf,
    #[arg(long, help = "Destination .deb output path")]
    pub output: PathBuf,
    #[arg(long, help = "Optional Maintainer field")]
    pub maintainer: Option<String>,
    #[arg(long, help = "Optional Depends field")]
    pub depends: Option<String>,
    #[arg(long, help = "Optional Description field")]
    pub description: Option<String>,
}

fn appimage_target(
    base: &Path,
    arch: Option<String>,
    version: Option<String>,
) -> CliResult<(String, String)> {
    let mut image = std::fs::File::open(base)?;
    let len = image.metadata()?.len();
    image.seek(SeekFrom::Start(len.saturating_sub(128)))?;
    let mut tail = Vec::new();
    image.take(128).read_to_end(&mut tail)?;
    if let Some((cpu, release)) = rust_base_identity(&tail)? {
        if arch.as_deref().is_some_and(|a| a != cpu)
            || version.as_deref().is_some_and(|v| v != release)
        {
            return Err(CliError::Message(format!(
                "AppImage base contains Shiraz {release} for {cpu}. Remove conflicting --arch or --version."
            )));
        }
        Ok((cpu.to_owned(), release.to_owned()))
    } else {
        Err(CliError::Message(
            "Missing Rust runtime identity. Download a current Shiraz Browser Base.".into(),
        ))
    }
}

fn prepare(args: PrepareArgs) -> CliResult<i32> {
    let apk = read_input(&args.apk, MAX_APK_BYTES)?;
    let version = args
        .version
        .as_deref()
        .unwrap_or(super::BUILD_VERSION.trim());
    let ApkPayload {
        mut meta,
        native_libs,
        min_sdk,
    } = ApkPayload::prepare_for_api(
        &apk,
        &args.arch,
        version,
        args.name.as_deref(),
        args.digitalis,
        args.runtime_api,
    )?;
    meta.aot = args.aot;
    let mut result = serde_json::to_value(&meta)?;
    result["min_sdk"] = json!(min_sdk);
    result["launch_properties"] = json!(build_launch_properties(&meta));
    let mut libraries = Vec::with_capacity(native_libs.len());
    // Never merge APK files into an existing directory (including symlinks).
    if let Some(dir) = &args.native_dir {
        std::fs::create_dir(dir)?;
    }
    for (name, data) in native_libs {
        if let Some(dir) = &args.native_dir {
            std::fs::File::create_new(dir.join(&name))?.write_all(&data)?;
        }
        libraries.push(json!({
            "name": name, "apk_entry": format!("lib/{}/{name}", meta.native_abi),
            "bytes": data.len(), "sha256": sha256_hex(&data),
        }));
    }
    result["native_payload"] = json!(libraries);
    super::print_pretty_sorted_json(result)?;
    Ok(0)
}

pub fn cmd_pkg(args: PkgArgs) -> CliResult<i32> {
    match args.command {
        PkgCommand::Prepare(sub) => prepare(sub),
        PkgCommand::Macos(sub) => {
            let base = read_input(&sub.base, MAX_BASE_BYTES)?;
            let apk = read_input(&sub.apk, MAX_APK_BYTES)?;
            let version = sub
                .version
                .as_deref()
                .unwrap_or(super::BUILD_VERSION.trim());
            let (archive, manifest) = shiraz_pkg::macos_bundle::assemble_macos_from_apk(
                &base,
                &apk,
                version,
                !sub.no_internet,
                !sub.no_sandbox,
            )?;
            write_package(&sub.output, &archive, false)?;
            println!(
                "MACOS_READY {} package={} sha256={}",
                sub.output.display(),
                manifest.package,
                sha256_hex(&archive)
            );
            Ok(0)
        }
        PkgCommand::Appimage(sub) => {
            let (architecture, version) = appimage_target(&sub.base, sub.arch, sub.version)?;
            let options = AppImageBuildOptions {
                architecture,
                version,
                name: sub.name,
                digitalis: sub.digitalis,
            };
            let result = build_appimage_from_base(&sub.base, &sub.apk, &sub.output, &options)?;
            println!(
                "APPIMAGE_READY {} size={} sha256={} overlay_sha256={}",
                sub.output.display(),
                result.footer.file_size,
                result.sha256_hex,
                result.footer.sha256_hex
            );
            Ok(0)
        }
        PkgCommand::Flatpak(sub) => {
            let (root, _) = resolve_shiraz_paths();
            let version = sub.version.unwrap_or_else(|| read_shiraz_version(&root));
            let options = FlatpakBuildOptions {
                allow_network: !sub.no_internet,
                allow_digitalis: sub.digitalis,
                app_id: sub.app_id,
                title: sub.name,
                version,
                timestamp: 0,
                runtime_repo: None,
            };
            let result = build_flatpak_from_base(&sub.base, &sub.apk, &sub.output, &options)?;
            println!(
                "FLATPAK_READY {} app_id={} sha256={}",
                sub.output.display(),
                result.app_id,
                result.sha256_hex
            );
            Ok(0)
        }
        PkgCommand::Deb(sub) => {
            let binary_bytes = std::fs::read(&sub.binary)?;
            let binary_name = sub
                .binary
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| CliError::Message("invalid UTF-8 binary filename".to_owned()))?
                .to_owned();
            let mut cfg = DebConfig::new(
                sub.package,
                sub.version,
                sub.arch,
                binary_name,
                binary_bytes,
            );
            if let Some(m) = sub.maintainer {
                cfg.maintainer = m;
            }
            if let Some(d) = sub.depends {
                cfg.depends = d;
            }
            if let Some(desc) = sub.description {
                cfg.description = desc;
            }
            build_deb_file(&cfg, &sub.output)?;
            println!("DEB_READY {}", sub.output.display());
            Ok(0)
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! Browser entry points. APK parsing, ABI choice and packaging live in the
//! same crates used by the native CLI. No server, filesystem or JS runtime
//! is required to run the builder.

use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use shiraz_pkg::{
    PkgError, Result,
    appimage::{AppImageBuildOptions, assemble_appimage_from_apk, rust_base_identity},
    flatpak::{FlatpakBuildOptions, assemble_flatpak_from_base},
    macos_bundle::{assemble_macos_from_apk, safe_bundle_stem},
    payload::{ApkPayload, build_launch_properties},
    sha256_hex,
};

#[cfg(target_arch = "wasm32")]
mod abi;

#[derive(Deserialize)]
#[serde(tag = "format", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Inspect {
        version: String,
    },
    AppImage {
        version: String,
    },
    Flatpak {
        version: String,
        #[serde(rename = "allowNetwork")]
        allow_network: bool,
    },
    Macos {
        version: String,
        #[serde(rename = "allowNetwork")]
        allow_network: bool,
        sandbox: bool,
    },
}

/// Return a small JSON result and a separate binary to avoid encoding an
/// entire package as JSON. Hash the output bytes, including the base.
pub fn assemble(request: &[u8], base: &[u8], apk: &[u8]) -> Result<(Value, Vec<u8>)> {
    let request: Request = serde_json::from_slice(request)?;
    match request {
        Request::Inspect { version } => Ok((inspect(apk, &version)?, Vec::new())),
        Request::AppImage { version } => {
            let (arch, _) = rust_base_identity(base)?.ok_or_else(|| {
                PkgError::InvalidInput("Select a current Rust AppImage base".into())
            })?;
            let options = AppImageBuildOptions {
                version,
                architecture: arch.to_owned(),
                ..Default::default()
            };
            let (bytes, _, meta) = assemble_appimage_from_apk(base, apk, &options)?;
            Ok((
                json!({
                    "package": meta.package, "architecture": meta.architecture,
                    "sha256": sha256_hex(&bytes),
                }),
                bytes,
            ))
        }
        Request::Flatpak {
            version,
            allow_network,
        } => {
            let options = FlatpakBuildOptions {
                version,
                allow_network,
                ..Default::default()
            };
            let result = assemble_flatpak_from_base(base, apk, &options)?;
            Ok((
                json!({
                    "package": result.package, "architecture": result.architecture,
                    "appId": result.app_id, "filename": result.filename,
                    "sha256": result.sha256_hex,
                }),
                result.bytes,
            ))
        }
        Request::Macos {
            version,
            allow_network,
            sandbox,
        } => {
            let (bytes, meta) =
                assemble_macos_from_apk(base, apk, &version, allow_network, sandbox)?;
            Ok((
                json!({
                    "package": meta.package, "architecture": meta.architecture,
                    "filename": format!("{}-macos-arm64.zip", safe_bundle_stem(&meta.package)),
                    "sha256": sha256_hex(&bytes),
                }),
                bytes,
            ))
        }
    }
}

fn inspect(apk: &[u8], version: &str) -> Result<Value> {
    let ApkPayload {
        meta,
        native_libs,
        min_sdk,
    } = ApkPayload::prepare(apk, "aarch64", version, None, false)?;
    let names: Vec<_> = native_libs.into_iter().map(|(name, _)| name).collect();
    let mut launch = json!({
        "architecture": meta.architecture, "min_sdk": min_sdk,
        "package": meta.package, "label": meta.title,
        "application": meta.application, "activity": meta.activity, "version": version,
        "sha256": meta.apk_sha256, "native": meta.native, "native_libs": names,
        "launch_properties": build_launch_properties(&meta),
        "application_properties": meta.application_properties,
    });
    // Icon resolution is optional. Only embed supported raster images.
    if let Ok((record, files)) = shiraz_apk::extract_icon_from_reader(&mut Cursor::new(apk))
        && let Some(name) = record.image.or(record.foreground)
        && let Some((_, data)) = files.into_iter().find(|(path, _)| path == &name)
    {
        let mime = match name.rsplit('.').next() {
            Some("png") => "image/png",
            Some("jpg" | "jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            _ => return Ok(launch),
        };
        launch["icon_base64"] = Value::String(STANDARD.encode(data));
        launch["icon_mime"] = Value::String(mime.into());
    }
    Ok(launch)
}

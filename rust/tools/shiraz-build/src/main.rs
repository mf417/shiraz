// SPDX-License-Identifier: GPL-3.0-only
//! Internal build inputs for Java generation and integration fixtures.
//! Ships with the source checkout only. Production entry points live in apps/.

mod flatpak;
mod probe;
mod web_deb;

use std::io::{self, Read};
use std::path::PathBuf;

use clap::Parser;
use serde_json::json;
use shiraz_apk::{
    Dex, application_metadata_for_apk, application_metadata_properties, inspect_apk_path,
};
use shiraz_art::session_locks::package_timestamps;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
enum Tool {
    /// Android framework resource IDs and names for generated Java.
    Attributes,
    /// Probe metadata for a fixture APK, including APKs without a DEX.
    Metadata {
        apk: PathBuf,
        data: PathBuf,
        /// Materialize install timestamps and the application library path for a device probe.
        #[arg(long)]
        native_dir: Option<PathBuf>,
    },
    /// Report manifest information without requiring a DEX.
    Manifest { apk: PathBuf },
    /// Read the same sync-adapter declarations as service registration.
    SyncAdapters { apk: PathBuf },
    /// Resolve method, field and type indices for a diagnostic DEX on stdin.
    DexSymbols,
    /// Prepare a command for an isolated ART fixture from a JSON spec on stdin.
    Probe,
    /// Derive Flatpak desktop files or write an OSTree tree from staged binaries.
    #[command(subcommand)]
    Flatpak(flatpak::Command),
    /// Assemble the Debian package for the local web server and its runtime.
    WebDeb(web_deb::Options),
}

fn main() -> Result<()> {
    let result = match Tool::parse() {
        Tool::Attributes => json!(shiraz_apk::android_attributes_iter().collect::<Vec<_>>()),
        Tool::Metadata {
            apk,
            data,
            native_dir,
        } => {
            let report = inspect_apk_path(&apk, false)?;
            let mut fields = application_metadata_for_apk(&apk, &report.manifest, &data)?;
            if let Some(dir) = native_dir {
                let timestamps = package_timestamps(&data, &report.apk_sha256)?;
                fields.insert(
                    "firstInstallTime".into(),
                    Some(timestamps.first_install_time.to_string()),
                );
                fields.insert(
                    "lastUpdateTime".into(),
                    Some(timestamps.last_update_time.to_string()),
                );
                fields.insert(
                    "nativeLibraryDir".into(),
                    Some(dir.to_string_lossy().into_owned()),
                );
            }
            print!("{}", application_metadata_properties(&fields));
            return Ok(());
        }
        Tool::Manifest { apk } => json!(inspect_apk_path(&apk, false)?.manifest),
        Tool::SyncAdapters { apk } => {
            let manifest = inspect_apk_path(&apk, false)?.manifest;
            json!(shiraz_registry::inspect_sync_adapters(&apk, &manifest)?)
        }
        Tool::DexSymbols => {
            let mut bytes = Vec::new();
            io::stdin()
                .take(shiraz_apk::MAX_ENTRY + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > shiraz_apk::MAX_ENTRY {
                return Err("DEX exceeds the APK entry limit".into());
            }
            let dex = Dex::parse(&bytes)?;
            json!({"methods": dex.methods, "fields": dex.fields, "types": dex.types})
        }
        Tool::Probe => probe::prepare()?,
        Tool::Flatpak(command) => command.execute()?,
        Tool::WebDeb(opts) => return web_deb::build(opts),
    };
    serde_json::to_writer(io::stdout().lock(), &result)?;
    Ok(())
}

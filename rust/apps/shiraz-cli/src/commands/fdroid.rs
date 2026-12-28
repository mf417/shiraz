// SPDX-License-Identifier: GPL-3.0-only
//! F-Droid catalog sync, download and verified installation.

use std::path::PathBuf;

use clap::{Args, Subcommand};
use serde_json::json;
use shiraz_fdroid::{fetch_apk, sync_repo};

use crate::commands::{CliError, CliResult};

#[derive(Debug, Args)]
pub struct FdroidArgs {
    #[command(subcommand)]
    pub action: FdroidAction,
}

#[derive(Debug, Subcommand)]
pub enum FdroidAction {
    #[command(about = "Download and verify the index, write <cache>/catalog.json")]
    Sync {
        #[arg(long)]
        cache: PathBuf,
        #[arg(
            long,
            default_value_t = 0,
            help = "Reuse a catalog younger than this many seconds"
        )]
        max_age: i64,
    },
    /// Install a catalog APK through the verified Shiraz app installer
    Install {
        package: String,
        #[arg(long)]
        cache: PathBuf,
        #[command(flatten)]
        sdk: super::SdkOptions,
        #[arg(long)]
        registry: Option<PathBuf>,
        #[arg(long)]
        no_aot: bool,
        #[arg(long)]
        strict_abi: bool,
    },
    #[command(about = "Download one catalog APK, SHA-256 checked against the signed index")]
    Fetch {
        package: String,
        #[arg(long)]
        cache: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
}

pub fn cmd_fdroid(args: FdroidArgs) -> CliResult<i32> {
    match args.action {
        FdroidAction::Sync { cache, max_age } => {
            let catalog =
                sync_repo(&cache, max_age).map_err(|err| CliError::Message(err.to_string()))?;
            let compatible = catalog.apps.iter().filter(|a| a.compatible).count();
            let payload = json!({
                "catalog": cache.join("catalog.json").to_string_lossy(),
                "apps": catalog.apps.len(),
                "compatible": compatible,
                "timestamp": catalog.repo.timestamp,
            });
            println!("{}", serde_json::to_string(&payload)?);
        }
        FdroidAction::Install {
            package,
            cache,
            sdk,
            registry,
            no_aot,
            strict_abi,
        } => {
            let stage = tempfile::tempdir()?;
            let result = fetch_apk(&cache, &package, stage.path())
                .map_err(|err| CliError::Message(err.to_string()))?;
            return super::app::install_checked(
                super::app::InstallAppArgs {
                    apk: result.path.into(),
                    sdk,
                    registry,
                    no_aot,
                    strict_abi,
                },
                shiraz_registry::EnrollOptions {
                    expected_package: Some(&package),
                    expected_sha256: Some(&result.sha256),
                    ..Default::default()
                },
            );
        }
        FdroidAction::Fetch {
            package,
            cache,
            output,
        } => {
            let result = fetch_apk(&cache, &package, &output)
                .map_err(|err| CliError::Message(err.to_string()))?;
            println!("{}", serde_json::to_string(&result)?);
        }
    }
    Ok(0)
}

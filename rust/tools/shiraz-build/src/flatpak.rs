// SPDX-License-Identifier: GPL-3.0-only
//! Native staging for the same OSTree format used by the CLI and WebAssembly.

use std::path::PathBuf;

use clap::{Args, Subcommand};
use serde_json::{Value, json};
use shiraz_ostree::static_delta::{
    build_flatpak_base_from_files_dir, build_flatpak_bundle_from_tree,
};
use shiraz_ostree::{
    DEFAULT_RUNTIME_BRANCH, DEFAULT_RUNTIME_REPO, flatpak_app_id, flatpak_desktop_entry,
    flatpak_metadata_ini, flatpak_metainfo_xml,
};
use shiraz_pkg::{files::write_package, flatpak::is_valid_flatpak_app_id};

use super::Result;

#[derive(Args)]
pub struct Runtime {
    #[arg(long, value_parser = ["x86_64", "aarch64"])]
    arch: String,
    #[arg(long, default_value = DEFAULT_RUNTIME_BRANCH)]
    runtime_branch: String,
    #[arg(long, default_value = DEFAULT_RUNTIME_REPO)]
    runtime_repo: String,
}

#[derive(Subcommand)]
pub enum Command {
    /// Resolve application identity and the sandbox, desktop and AppStream metadata.
    Layout {
        #[command(flatten)]
        runtime: Runtime,
        #[arg(long)]
        package: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        app_id: Option<String>,
        #[arg(long)]
        no_network: bool,
    },
    /// Pack the application-independent runtime part for the browser builder.
    Base {
        #[command(flatten)]
        runtime: Runtime,
        #[arg(long)]
        files: PathBuf,
        #[arg(long)]
        version: String,
        #[arg(long)]
        output: PathBuf,
    },
    /// Export a staged application as a single-file bundle.
    Bundle {
        #[command(flatten)]
        runtime: Runtime,
        #[arg(long)]
        stage: PathBuf,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        timestamp: Option<u64>,
    },
}

impl Runtime {
    fn validate(&self) -> Result<()> {
        if self.runtime_branch.is_empty()
            || !self
                .runtime_branch
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            || self.runtime_repo.chars().any(char::is_control)
        {
            return Err("invalid Flatpak runtime branch or repository".into());
        }
        Ok(())
    }
}

fn check_app_id(id: &str) -> Result<()> {
    if !is_valid_flatpak_app_id(id) {
        return Err(format!("invalid Flatpak application ID {id:?}").into());
    }
    Ok(())
}

impl Command {
    pub fn execute(self) -> Result<Value> {
        let (output, bytes) = match self {
            Self::Layout {
                runtime,
                package,
                title,
                app_id,
                no_network,
            } => {
                runtime.validate()?;
                let id = app_id.unwrap_or_else(|| flatpak_app_id(&package));
                check_app_id(&id)?;
                let version = include_str!("../../../../VERSION").trim();
                return Ok(json!({
                    "app_id": id,
                    "runtime_branch": runtime.runtime_branch,
                    "runtime_repo": runtime.runtime_repo,
                    "desktop": flatpak_desktop_entry(&id, &title),
                    "metainfo": flatpak_metainfo_xml(&id, &title, &package, version),
                    "metadata": flatpak_metadata_ini(&id, &runtime.arch, &runtime.runtime_branch, !no_network),
                }));
            }
            Self::Base {
                runtime,
                files,
                version,
                output,
            } => {
                runtime.validate()?;
                let bytes = build_flatpak_base_from_files_dir(
                    &files,
                    &version,
                    &runtime.arch,
                    &runtime.runtime_branch,
                    &runtime.runtime_repo,
                    true,
                )?;
                (output, bytes)
            }
            Self::Bundle {
                runtime,
                stage,
                app_id,
                output,
                timestamp,
            } => {
                runtime.validate()?;
                check_app_id(&app_id)?;
                let bytes = build_flatpak_bundle_from_tree(
                    &stage,
                    &app_id,
                    &runtime.arch,
                    "stable",
                    &runtime.runtime_repo,
                    true,
                    timestamp,
                )?;
                (output, bytes)
            }
        };
        write_package(&output, &bytes, false)?;
        Ok(json!({ "bytes": bytes.len() }))
    }
}

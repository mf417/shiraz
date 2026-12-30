// SPDX-License-Identifier: GPL-3.0-only
//! Configuration APKs are mounted individually, never added to the class path.
#![forbid(unsafe_code)]

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use serde::Serialize;
use shiraz_apk::{
    ApkReport, BoundedZip, NativeLibraryReport, inspect_apk_reader, is_native_so_path,
};

use crate::{ArtError, Result, RunActivityOptions};

/// A configuration APK matched to its base package and version. Local mount
/// paths are private to the launcher. Each split keeps its own digest.
#[derive(Debug, Serialize)]
pub struct Split {
    pub name: String,
    #[serde(skip)]
    pub(crate) path: PathBuf,
    #[serde(rename = "apk_sha256")]
    pub digest: String,
    pub native_abis: Vec<String>,
    pub native_libraries: Vec<NativeLibraryReport>,
}

/// Inspect the configuration files using the same content limits and matching
/// rules as a direct launch. This operation never opens an app profile or
/// grants access to data. Signer checks for profile access happen at launch.
pub fn inspect_splits(
    base: &ApkReport,
    native: Option<&Path>,
    resources: &[PathBuf],
) -> Result<Vec<Split>> {
    collect_splits(
        base,
        native,
        resources,
        #[cfg(target_os = "linux")]
        None,
    )
}

#[cfg(target_os = "linux")]
struct Launch<'a> {
    files: &'a crate::private_files::PrivateFiles,
    env: &'a std::collections::BTreeMap<String, String>,
}

pub(crate) fn stage(
    opts: &RunActivityOptions,
    #[cfg(target_os = "linux")] files: Option<&crate::private_files::PrivateFiles>,
) -> Result<Vec<Split>> {
    if opts.registry.is_some() {
        return Err(ArtError::Format(
            "Registered split APK launch is not implemented".into(),
        ));
    }
    collect_splits(
        &opts.report,
        opts.native_split.as_deref(),
        &opts.resource_splits,
        #[cfg(target_os = "linux")]
        files.map(|files| Launch {
            files,
            env: &opts.environ,
        }),
    )
}

fn collect_splits(
    base: &ApkReport,
    native: Option<&Path>,
    resources: &[PathBuf],
    #[cfg(target_os = "linux")] launch: Option<Launch<'_>>,
) -> Result<Vec<Split>> {
    if resources.len() > 32 {
        return Err(ArtError::Format("Too many resource splits".into()));
    }
    let parts = native
        .into_iter()
        .map(|p| (p, true))
        .chain(resources.iter().map(|p| (p.as_path(), false)));
    let mut splits: Vec<Split> = Vec::new();
    let mut budget = shiraz_apk::MAX_TOTAL;
    for (source, native) in parts {
        let path = source.canonicalize()?;
        #[cfg(target_os = "linux")]
        let (path, staged) = if let Some(ctx) = &launch {
            let (copy, digest) = ctx.files.apk(&path, splits.len() + 1)?;
            let slot = crate::launch_input::Slot::split(ctx.env, &path, &digest);
            (copy, Some((digest, slot)))
        } else {
            (path, None)
        };
        let split = inspect(
            path,
            base,
            native,
            &mut budget,
            #[cfg(target_os = "linux")]
            staged,
        )?;
        if splits.iter().any(|s| s.name == split.name) {
            return Err(ArtError::Format("Duplicate APK split name".into()));
        }
        #[cfg(target_os = "linux")]
        let split = if let Some(ctx) = &launch {
            ctx.files.name_split(split)?
        } else {
            split
        };
        splits.push(split);
    }
    // Keep profile identity stable even if the caller reorders splits.
    splits.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(splits)
}

fn inspect(
    path: PathBuf,
    base: &ApkReport,
    native: bool,
    budget: &mut u64,
    #[cfg(target_os = "linux")] staged: Option<(
        shiraz_types::Sha256,
        Option<crate::launch_input::Slot>,
    )>,
) -> Result<Split> {
    let mut file = BufReader::new(File::open(&path)?);
    let zip = BoundedZip::open(&mut file, true)?;
    for entry in zip.entries() {
        *budget = budget
            .checked_sub(entry.size)
            .ok_or_else(|| ArtError::Format("Total split size limit exceeded".into()))?;
        let name = entry.name.as_str();
        let common = matches!(name, "AndroidManifest.xml" | "stamp-cert-sha256")
            || name.starts_with("META-INF/");
        let allowed = if native {
            is_native_so_path(name)
        } else {
            name == "resources.arsc" || name.starts_with("res/") || name.starts_with("assets/")
        };
        if !common && !allowed {
            return Err(ArtError::Format(
                "Unexpected code or content in configuration split".into(),
            ));
        }
    }
    if !native && !zip.contains("resources.arsc") {
        return Err(ArtError::Format(
            "Missing resource table in configuration split".into(),
        ));
    }
    // Recheck the aggregate size, allowed entries and base/split relationship
    // for every launch, even when the ELF inventory is cached.
    #[cfg(target_os = "linux")]
    if let Some((digest, slot)) = staged {
        if let Some(report) = slot.as_ref().and_then(|s| s.read())
            && report.apk_sha256 == digest.as_ref()
        {
            return validate(path, base, native, report);
        }
        let report = shiraz_apk::dex::inspect_staged_apk(zip, &digest, false)?;
        if let Some(slot) = slot {
            slot.save(&report);
        }
        return validate(path, base, native, report);
    }
    drop(zip);
    validate(
        path,
        base,
        native,
        inspect_apk_reader(&mut file, false, None)?,
    )
}

fn validate(path: PathBuf, base: &ApkReport, native: bool, info: ApkReport) -> Result<Split> {
    let part = &info.manifest;
    if part.package != base.manifest.package
        || part.version_code != base.manifest.version_code
        || part.version_code_major != base.manifest.version_code_major
    {
        return Err(ArtError::Format(
            "Split package/version does not match the base APK".into(),
        ));
    }
    let name = part.split_name.as_deref().unwrap_or_default();
    if name.is_empty()
        || name.len() > 245
        || name
            .split('.')
            .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    {
        return Err(ArtError::Format("Invalid configuration split name".into()));
    }
    if part.application_has_code.as_deref() != Some("false")
        || !info.dex.is_empty()
        || !part.activities.is_empty()
        || !part.services.is_empty()
        || !part.providers.is_empty()
        || !part.receivers.is_empty()
        || !part.activity_aliases.is_empty()
    {
        return Err(ArtError::Format(
            "Code and component splits are unsupported".into(),
        ));
    }
    if native && (!base.native_abis.is_empty() || info.native_abis.is_empty()) {
        return Err(ArtError::Format(
            "Expected a native-only split and a base without native libraries".into(),
        ));
    }
    Ok(Split {
        name: name.to_owned(),
        path,
        digest: info.apk_sha256,
        native_abis: info.native_abis,
        native_libraries: info.native_libraries,
    })
}

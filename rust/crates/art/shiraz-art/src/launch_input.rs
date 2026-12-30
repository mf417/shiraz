// SPDX-License-Identifier: GPL-3.0-only
//! Direct launch inspection. On a miss, validate and execute the same
//! privately staged bytes. Hits skip inventory work, never the digest
//! comparison when starting a new process.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use shiraz_apk::{ApkReport, BoundedZip, dex::inspect_staged_apk};

use crate::{ArtError, Result, RunActivityOptions, host_cache, private_files::PrivateFiles};

type Env = BTreeMap<String, String>;
const FORMAT: &[u8] = concat!("shiraz/launch/", env!("SHIRAZ_INSPECT_GENERATOR")).as_bytes();

pub struct StagedBase {
    pub(crate) files: PrivateFiles,
    pub(crate) path: PathBuf,
    pub(crate) source: PathBuf,
    pub(crate) digest: shiraz_types::Sha256,
}

impl StagedBase {
    pub fn run(self, opts: &RunActivityOptions) -> Result<i32> {
        crate::art_runner::run_inner(opts, Some(self))
    }
}

pub(crate) struct Slot {
    path: PathBuf,
    key: host_cache::Key,
}

impl Slot {
    fn new(env: &Env, path: &Path, key: host_cache::Key, kind: &str) -> Option<Self> {
        if !env.get("SHIRAZ_FAST_INSPECT").is_some_and(|s| s == "1") {
            return None;
        }
        let dir = host_cache::directory(env, "launch")?;
        let name = Sha256::digest(path.as_os_str().as_encoded_bytes());
        Some(Self {
            path: dir.join(format!("{kind}-{name:x}")),
            key,
        })
    }

    pub(crate) fn split(env: &Env, source: &Path, digest: &shiraz_types::Sha256) -> Option<Self> {
        let key = Sha256::new()
            .chain_update(FORMAT)
            .chain_update(digest.as_ref())
            .finalize();
        Self::new(env, source, key.into(), "split")
    }

    fn base(env: &Env, path: &Path) -> Option<Self> {
        let key = file_key(path, &fs::metadata(path).ok()?, b"base")?;
        Self::new(env, path, key, "base")
    }

    fn label(env: &Env, path: &Path, file: &File) -> Option<Self> {
        if env.get("SHIRAZ_FAST_INSPECT").is_some_and(|s| s != "1") {
            return None;
        }
        let key = file_key(path, &file.metadata().ok()?, b"label")?;
        let dir = host_cache::directory(env, "labels")?;
        // A collision evicts an entry. Reading always checks the entire key.
        Some(Self {
            path: dir.join(format!("{:02x}", key[0])),
            key,
        })
    }

    pub(crate) fn read(&self) -> Option<ApkReport> {
        serde_json::from_slice(&host_cache::read(&self.path, &self.key)?).ok()
    }

    pub(crate) fn save(&self, report: &ApkReport) {
        if let Ok(bytes) = serde_json::to_vec(report) {
            host_cache::write(&self.path, &self.key, &bytes);
        }
    }
}

fn file_key(path: &Path, m: &fs::Metadata, kind: &[u8]) -> Option<host_cache::Key> {
    if !m.is_file() {
        return None;
    }
    let identity = (
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    );
    let key = Sha256::new()
        .chain_update(FORMAT)
        .chain_update(kind)
        .chain_update(path.as_os_str().as_encoded_bytes())
        .chain_update(serde_json::to_vec(&identity).ok()?)
        .finalize();
    Some(key.into())
}

/// Resolve a display label for a command-line query. This cache is never
/// consulted for package identity, installation, launch or packaging.
pub fn display_label(path: &Path, env: &Env) -> shiraz_apk::Result<String> {
    const MAX_BYTES: usize = 1024;
    let mut file = File::open(path)?;
    let Some(slot) = Slot::label(env, path, &file) else {
        return shiraz_apk::fast_resolve_label_from_reader(&mut file);
    };
    if let Some(bytes) = host_cache::read(&slot.path, &slot.key)
        && bytes.len() <= MAX_BYTES
        && let Ok(label) = std::str::from_utf8(&bytes)
    {
        return Ok(label.to_owned());
    }
    let label = shiraz_apk::fast_resolve_label_from_reader(&mut file)?;
    // Use the open file for both observations, even if its path was replaced.
    if label.len() <= MAX_BYTES
        && let Ok(m) = file.metadata()
        && file_key(path, &m, b"label") == Some(slot.key)
    {
        host_cache::write(&slot.path, &slot.key, label.as_bytes());
    }
    Ok(label)
}

pub fn inspect(apk: &Path, env: &Env) -> Result<(ApkReport, Option<StagedBase>)> {
    let source = apk.canonicalize()?;
    let slot = Slot::base(env, &source);
    if let Some(report) = slot.as_ref().and_then(Slot::read) {
        return Ok((report, None));
    }
    let files = PrivateFiles::new(false)?;
    let (path, digest) = files.apk(&source, 0)?;
    let zip = BoundedZip::open(BufReader::new(File::open(&path)?), true)?;
    let report = inspect_staged_apk(zip, &digest, true)?;
    if let Some(slot) = slot {
        if !Slot::base(env, &source).is_some_and(|after| slot.key == after.key) {
            return Err(ArtError::Permission("APK changed during inspection".into()));
        }
        slot.save(&report);
    }
    Ok((
        report,
        Some(StagedBase {
            files,
            path,
            source,
            digest,
        }),
    ))
}

/// Populate the same private caches used by a sandboxed activity worker.
/// Installation already inspected the enrolled object. Keep its launch data
/// without storing the (potentially large) DEX and ELF symbol inventories.
pub fn prepare_installed(
    root: &Path,
    apk: &Path,
    expected: &str,
    report: &ApkReport,
    env: &Env,
    sdk: shiraz_types::android::SdkLevel,
) -> Result<()> {
    if report.apk_sha256 != expected {
        return Err(ArtError::Permission("Enrolled APK changed".into()));
    }
    let source = apk.canonicalize()?;
    let slot = Slot::base(env, &source);
    let files = PrivateFiles::new(false)?;
    let (snapshot, digest) = files.apk(&source, 0)?;
    if digest.as_ref() != expected {
        return Err(ArtError::Permission("Enrolled APK changed".into()));
    }
    if let Some(slot) = slot
        && Slot::base(env, &source).is_some_and(|after| slot.key == after.key)
    {
        let launch = ApkReport {
            framework_fields: Vec::new(),
            framework_types: Vec::new(),
            framework_methods: Vec::new(),
            native_libraries: Vec::new(),
            analysis_kind: "launch validation".into(),
            schema: report.schema,
            apk_sha256: report.apk_sha256.clone(),
            manifest: report.manifest.clone(),
            dex: report.dex.clone(),
            native_abis: report.native_abis.clone(),
            host_native_candidate: report.host_native_candidate,
            limitations: report.limitations.clone(),
            runnable: None,
            compatibility_verified: false,
        };
        slot.save(&launch);
    }
    // Warm the SDK independently of the optional native payload.
    let sdk_result = crate::managed_sdk::prewarm(root, sdk, env);
    if let Some(abi) = shiraz_platform::abi::native_abi(None)
        && report.native_abis.iter().any(|a| a == abi.as_str())
        && env.get("SHIRAZ_CACHE_NATIVE_LIBS").is_none_or(|v| v == "1")
    {
        let arch = if abi == shiraz_platform::abi::Abi::X86_64 {
            "x86_64"
        } else {
            "aarch64"
        };
        if let Some((dir, key)) = native_slot(env, expected, arch) {
            let path = dir.join(format!("{expected}-{arch}"));
            if !path.exists() {
                let temp = tempfile::tempdir_in(&dir)?;
                let stage = temp.path().join("stage");
                fs::create_dir(&stage)?;
                let payload = stage.join("libs");
                let libs = crate::extract_native(&snapshot, &payload, arch, None)?;
                if !libs.is_empty() {
                    let index = native_index(&payload)?;
                    host_cache::write(&stage.join("index"), &key, &index);
                    // Publish only a complete directory. Another installer may win.
                    if stage.join("index").is_file() && !path.exists() {
                        fs::rename(stage, path)?;
                    }
                }
            }
        }
    }
    sdk_result
}

fn native_slot(env: &Env, digest: &str, arch: &str) -> Option<(PathBuf, host_cache::Key)> {
    shiraz_types::Sha256::parse(digest).ok()?;
    let dir = host_cache::directory(env, "installed-native")?;
    let key = Sha256::new()
        .chain_update(FORMAT)
        .chain_update(digest)
        .chain_update(arch)
        .finalize();
    Some((dir, key.into()))
}

// The directory is private to the host. Pin the exact set of extracted files
// and their identities so a partial eviction or edit is treated as a miss.
fn native_index(path: &Path) -> Result<Vec<u8>> {
    let mut files = Vec::new();
    if !path.symlink_metadata()?.is_dir() {
        return Err(ArtError::Format("Invalid native cache directory".into()));
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let m = entry.metadata()?;
        if !m.is_file() || m.nlink() != 1 || files.len() >= shiraz_apk::native::MAX_NATIVE_COUNT {
            return Err(ArtError::Format("Invalid native cache entry".into()));
        }
        files.push((
            entry.file_name().into_encoded_bytes(),
            m.dev(),
            m.ino(),
            m.len(),
            m.ctime(),
            m.ctime_nsec(),
        ));
    }
    files.sort_unstable();
    Ok(serde_json::to_vec(&files)?)
}

/// A single sandboxed worker claims the prepared directory after staging
/// and verifying its base APK. Misses and cross-device moves use the ZIP.
pub(crate) fn take_native(env: &Env, digest: &str, arch: &str, dest: &Path) -> bool {
    let Some((dir, key)) = native_slot(env, digest, arch) else {
        return false;
    };
    let slot = dir.join(format!("{digest}-{arch}"));
    if !slot.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let Ok(temp) = tempfile::tempdir_in(dir) else {
        return false;
    };
    let claim = temp.path().join("claim");
    if fs::rename(slot, &claim).is_err() {
        return false;
    }
    let payload = claim.join("libs");
    host_cache::read(&claim.join("index"), &key).is_some_and(|expected| {
        native_index(&payload).is_ok_and(|actual| actual.as_slice() == expected.as_ref())
            && fs::rename(payload, dest).is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_handoff_rejects_modified_entries_and_is_single_use() {
        let temp = tempfile::tempdir().unwrap();
        let env = Env::from([("XDG_CACHE_HOME".into(), temp.path().display().to_string())]);
        let digest = "a".repeat(64);
        let (dir, key) = native_slot(&env, &digest, "x86_64").unwrap();
        let slot = dir.join(format!("{digest}-x86_64"));
        let dest = temp.path().join("app_lib");
        let lib = slot.join("libs/libtest.so");
        let publish = || {
            fs::create_dir_all(slot.join("libs")).unwrap();
            fs::write(&lib, b"original").unwrap();
            let index = native_index(&slot.join("libs")).unwrap();
            host_cache::write(&slot.join("index"), &key, &index);
        };
        publish();
        fs::write(&lib, b"changed").unwrap();
        assert!(!take_native(&env, &digest, "x86_64", &dest));
        assert!(!dest.exists());
        publish();
        assert!(!take_native(&env, &digest, "aarch64", &dest));
        assert!(take_native(&env, &digest, "x86_64", &dest));
        assert_eq!(fs::read(dest.join("libtest.so")).unwrap(), b"original");
        assert!(!take_native(&env, &digest, "x86_64", &dest));
    }
}

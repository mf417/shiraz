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
        let m = fs::metadata(path).ok()?;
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
            .chain_update(path.as_os_str().as_encoded_bytes())
            .chain_update(serde_json::to_vec(&identity).ok()?)
            .finalize();
        Self::new(env, path, key.into(), "base")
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

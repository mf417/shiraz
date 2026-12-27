// SPDX-License-Identifier: GPL-3.0-only
//! Bounded host cache for SDK overlays and launch metadata. Never read an
//! executable or an APK report from directories writable by an app.

use sha2::{Digest, Sha256};
use shiraz_platform::lock::{atomic_write_file, ensure_private_dir};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::sync::Arc;
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
};

const LIMIT: u64 = 16 * 1024 * 1024;
pub(crate) type Key = [u8; 32];

pub(crate) fn directory(env: &BTreeMap<String, String>, group: &str) -> Option<PathBuf> {
    let base = shiraz_platform::paths::xdg_cache_home(env).ok()?;
    let dir = base.join("shiraz").join(group);
    ensure_private_dir(&dir).ok()?;
    // A shared or redirected parent could replace the directory under us.
    for path in [&base, &base.join("shiraz"), &dir] {
        let m = fs::symlink_metadata(path).ok()?;
        if !m.is_dir() || m.uid() != rustix::process::geteuid().as_raw() || m.mode() & 0o022 != 0 {
            return None;
        }
    }
    Some(dir)
}

// Fixed slots bound disk usage across upgrades. The input key and output
// checksum live in the same atomically replaced file as the payload.
pub(crate) fn read(path: &Path, key: &Key) -> Option<Arc<[u8]>> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let m = file.metadata().ok()?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o777 != 0o400
        || !(65..=LIMIT + 64).contains(&m.len())
    {
        return None;
    }
    let mut header = [0; 64];
    file.read_exact(&mut header).ok()?;
    if header[..32] != *key {
        return None;
    }
    let mut payload = Vec::with_capacity((m.len() - 64) as usize);
    file.take(LIMIT + 1).read_to_end(&mut payload).ok()?;
    (payload.len() as u64 == m.len() - 64 && Sha256::digest(&payload)[..] == header[32..])
        .then(|| payload.into())
}

pub(crate) fn write(path: &Path, key: &Key, payload: &[u8]) {
    if payload.is_empty() || payload.len() as u64 > LIMIT {
        return;
    }
    let mut entry = Vec::with_capacity(64 + payload.len());
    entry.extend_from_slice(key);
    entry.extend_from_slice(&Sha256::digest(payload));
    entry.extend_from_slice(payload);
    // A full or read-only cache must not prevent a launch.
    let _ = atomic_write_file(path, &entry, 0o400, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn disk_hits_require_private_intact_files_and_matching_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let env = BTreeMap::from([("XDG_CACHE_HOME".into(), dir.path().display().to_string())]);
        let path = directory(&env, "sdk").unwrap().join("slot");
        let key = [7; 32];
        let bytes = b"example payload";
        write(&path, &key, bytes);
        assert_eq!(&*read(&path, &key).unwrap(), bytes);
        assert!(read(&path, &[6; 32]).is_none());
        let mut corrupt = fs::read(&path).unwrap();
        corrupt[64] ^= 1;
        atomic_write_file(&path, &corrupt, 0o400, false).unwrap();
        assert!(read(&path, &key).is_none());
        write(&path, &key, bytes);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read(&path, &key).is_none());
        write(&path, &key, bytes);
        let other = dir.path().join("other");
        fs::hard_link(&path, &other).unwrap();
        assert!(read(&path, &key).is_none());
        fs::remove_file(&path).unwrap();
        symlink(&other, &path).unwrap();
        assert!(read(&path, &key).is_none());
        write(&path, &key, b"rebuilt");
        assert_eq!(&*read(&path, &key).unwrap(), b"rebuilt");
        assert_eq!(&*read(&other, &key).unwrap(), bytes);
    }
}

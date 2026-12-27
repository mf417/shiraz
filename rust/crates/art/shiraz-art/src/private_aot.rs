// SPDX-License-Identifier: GPL-3.0-only
//! Only map cache entries that belong to this launch. In particular, never
//! give an APK read access to a shared AOT directory or use its APK symlinks
//! in place of the byte-verified private input.
#![forbid(unsafe_code)]

use crate::RunActivityOptions;
use shiraz_types::android::SdkLevel;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub(crate) struct Compiled {
    pub cache: PathBuf,
    pub framework: Option<PathBuf>,
    pub app: bool,
    pub files: Vec<String>,
}

fn owned(path: &Path, directory: bool) -> bool {
    path.symlink_metadata().is_ok_and(|m| {
        m.uid() == rustix::process::geteuid().as_raw()
            && m.mode() & 0o022 == 0
            && if directory {
                m.is_dir()
            } else {
                m.is_file() && m.len() > 0
            }
    })
}

pub(crate) fn select(
    opts: &RunActivityOptions,
    sdk: SdkLevel,
    isa: &str,
    apk: &Path,
) -> Option<Compiled> {
    let cache = match opts.environ.get("SHIRAZ_AOT_DIR") {
        Some(dir) => PathBuf::from(dir.trim()),
        None => shiraz_aot::aot_cache_root(Some(&opts.environ)).ok()?,
    };
    let boot = cache.join("boot");
    if !cache.is_absolute()
        || !owned(&cache, true)
        || !owned(&boot, true)
        || !owned(&boot.join(isa), true)
        || cache.canonicalize().ok()? != cache
        || !shiraz_aot::boot_image_ready_for_isa(&cache, &opts.host, isa)
    {
        return None;
    }
    let mut files = shiraz_aot::expected_boot_files(&boot, isa);
    if !files.iter().all(|p| owned(p, false)) {
        return None;
    }
    let framework = framework_files(opts, &cache, sdk, isa, &mut files);
    let pair = framework
        .as_ref()
        .and_then(|_| stage_app(opts, &cache, isa, apk));
    let app = pair.is_some();
    files.extend(pair.into_iter().flatten());
    Some(Compiled {
        cache,
        framework,
        app,
        files: files.into_iter().map(|p| p.display().to_string()).collect(),
    })
}

fn framework_files(
    opts: &RunActivityOptions,
    cache: &Path,
    sdk: SdkLevel,
    isa: &str,
    files: &mut Vec<PathBuf>,
) -> Option<PathBuf> {
    let stage = cache.join("stage");
    let oat = stage.join("oat");
    if opts.network_check.is_some()
        || ![&stage, &oat, &oat.join(isa)]
            .into_iter()
            .all(|p| owned(p, true))
    {
        return None;
    }
    let jar = crate::managed_sdk::compiled_framework(cache, isa, &opts.root, &opts.host, sdk)?;
    let compiled = oat.join(isa).join(jar.file_name()?);
    let assets = [
        jar.clone(),
        compiled.with_extension("odex"),
        compiled.with_extension("vdex"),
    ];
    if !assets.iter().all(|p| owned(p, false)) {
        return None;
    }
    files.extend(assets);
    Some(jar)
}

// ART looks in oat/<isa>/ next to the private base.apk. Only add the
// two files to the mount list once both have been staged successfully.
fn stage_app(
    opts: &RunActivityOptions,
    cache: &Path,
    isa: &str,
    apk: &Path,
) -> Option<[PathBuf; 2]> {
    let sha: shiraz_types::Sha256 = opts.report.apk_sha256.parse().ok()?;
    if !shiraz_aot::app_aot_ready_for_isa(&sha, cache, &opts.root, &opts.host, isa, Some(true)) {
        return None;
    }
    let stem = cache.join("stage/oat").join(isa).join(sha.as_str());
    let dir = apk.parent()?.join("oat").join(isa);
    let target = dir.join(apk.file_name()?);
    let pair = [target.with_extension("odex"), target.with_extension("vdex")];
    fs::create_dir_all(dir).ok()?;
    for dest in &pair {
        let source = stem.with_extension(dest.extension()?);
        if !owned(&source, false) {
            return None;
        }
        if let Err(e) = fs::hard_link(&source, dest) {
            if e.kind() != io::ErrorKind::CrossesDevices {
                return None;
            }
            copy_artifact(&source, dest)?;
        }
    }
    Some(pair)
}

// /tmp is often a separate tmpfs. Bound the fallback copy, and leave
// the JIT enabled on any failure, including a full temporary filesystem.
fn copy_artifact(source: &Path, dest: &Path) -> Option<()> {
    let input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(source)
        .ok()?;
    let meta = input.metadata().ok()?;
    if !meta.is_file() || !(1..=shiraz_verify::MAX_APK_BYTES).contains(&meta.len()) {
        return None;
    }
    let mut output = File::create_new(dest).ok()?;
    let bytes = io::copy(&mut input.take(meta.len() + 1), &mut output).ok()?;
    (bytes == meta.len()).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn copying_between_filesystems_requires_private_regular_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("copy");
        let link = dir.path().join("link");
        fs::write(&source, b"compiled").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&source, &link).unwrap();
        assert!(owned(&source, false));
        assert!(!owned(&link, false));
        assert!(copy_artifact(&link, &dest).is_none());
        assert!(copy_artifact(&source, &dest).is_some());
        assert!(copy_artifact(&source, &dest).is_none());
        fs::write(&source, b"changed").unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"compiled");
        fs::set_permissions(&source, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(!owned(&source, false));
    }
}

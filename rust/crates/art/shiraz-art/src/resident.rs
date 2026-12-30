// SPDX-License-Identifier: GPL-3.0-only
//! Linux resident activities. A host-only lease lasts exactly as long as
//! the supervisor. The guest sees two individual files and no control socket.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{ArtError, Result, RunActivityOptions};
use sha2::{Digest, Sha256};
use shiraz_platform::PlatformError;
use shiraz_platform::lock::{AdvisoryLock, LockMode, atomic_write_file, ensure_private_dir};
use shiraz_types::window::{Action, REPLY, REQUEST, Request};

pub use shiraz_types::window::Operation;

pub enum Outcome {
    Launch(Session),
    Complete(&'static str),
    Cold,
}

pub struct Session {
    _lease: AdvisoryLock,
    base: PathBuf,
    bridge: PathBuf,
    preload: String,
}

fn invalid(message: &str) -> ArtError {
    ArtError::Format(message.to_owned())
}

fn identity(opts: &RunActivityOptions) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"shiraz/resident/v1");
    hash.update(serde_json::to_vec(&(
        &opts.root,
        &opts.host,
        &opts.report.apk_sha256,
        &opts.report.manifest.package,
        opts.width,
        opts.height,
        opts.log_level,
        opts.isolate,
        opts.allow_network,
        opts.allow_isolated_network,
        opts.timeout,
        &opts.device_profile,
        &opts.native_split,
        &opts.resource_splits,
    ))?);
    // Both content and file identity matter. In particular a replaced split
    // must not activate the old process even if it kept its path and mtime.
    for path in std::iter::once(&opts.apk)
        .chain(opts.native_split.iter())
        .chain(opts.resource_splits.iter())
        .chain(opts.device_profile.iter())
    {
        let path = path.canonicalize()?;
        let meta = fs::metadata(&path)?;
        hash.update(serde_json::to_vec(&(
            path,
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            meta.ctime(),
            meta.ctime_nsec(),
        ))?);
    }
    for (name, value) in &opts.environ {
        if (name.starts_with("SHIRAZ_")
            || matches!(
                name.as_str(),
                "XDG_DATA_HOME"
                    | "XDG_CONFIG_HOME"
                    | "DISPLAY"
                    | "WAYLAND_DISPLAY"
                    | "SDL_VIDEODRIVER"
                    | "XDG_SESSION_TYPE"
                    | "LANG"
                    | "LC_ALL"
                    | "HOME"
            ))
            && !matches!(
                name.as_str(),
                "SHIRAZ_REQUEST_US"
                    | "SHIRAZ_ANIMATION_PROFILE"
                    | "SHIRAZ_FRAME_STATS"
                    | "SHIRAZ_PRESENT_SNAPSHOT"
                    | "SHIRAZ_LIVE_INPUT"
                    | "SHIRAZ_LIVE_SNAPSHOT"
            )
        {
            hash.update(serde_json::to_vec(&(name, value))?);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn endpoint(opts: &RunActivityOptions, create: bool) -> Result<Option<PathBuf>> {
    let runtime = shiraz_platform::paths::xdg_runtime_dir(&opts.environ)?;
    let dir = runtime.join("shiraz-windows");
    if !create && !dir.try_exists()? {
        return Ok(None);
    }
    for path in [&runtime, &dir] {
        ensure_private_dir(path)?;
        if path.symlink_metadata()?.uid() != rustix::process::geteuid().as_raw() {
            return Err(ArtError::Permission(
                "Expected a private user runtime directory".into(),
            ));
        }
    }
    Ok(Some(dir.join(identity(opts)?)))
}

fn lease(base: &Path) -> Result<Option<AdvisoryLock>> {
    match AdvisoryLock::acquire(&base.with_extension("owner"), LockMode::Exclusive, false) {
        Ok(lock) => Ok(Some(lock)),
        Err(PlatformError::LockBusy(_)) => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn open(path: &Path, write: bool) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(write)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)?;
    let m = file.metadata()?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o077 != 0
        || m.len() != 8
    {
        return Err(invalid("Invalid window channel"));
    }
    Ok(file)
}

/// A normal launcher can focus an existing window. Enabling this on the
/// first open does not change window-close semantics or start a background app.
pub fn auto_reuse(root: &Path, env: &BTreeMap<String, String>) -> bool {
    env.get("SHIRAZ_REUSE_WINDOWS").is_none_or(|s| s != "0") && bridge_path(root).is_ok()
}

pub fn dispatch(opts: &RunActivityOptions, operation: Option<Operation>) -> Result<Outcome> {
    if !opts.sandbox
        || opts.registry.is_some()
        || opts.frames.is_some()
        || opts.timeout.is_some()
        || opts.network_check.is_some()
    {
        return Err(invalid("Expected an interactive sandboxed window"));
    }
    let op = operation.unwrap_or(Operation::Open);
    let auto = operation.is_none() && auto_reuse(&opts.root, &opts.environ);
    let create = auto || matches!(operation, Some(Operation::Open | Operation::Prepare));
    let base = match endpoint(opts, create) {
        Ok(Some(path)) => path,
        Ok(None) => return absent(operation),
        // An unset or unusable private runtime directory should never
        // prevent a regular launch on a host without window controls.
        Err(_) if operation.is_none() => return Ok(Outcome::Cold),
        Err(error) => return Err(error),
    };
    if !create && !base.with_extension("owner").exists() {
        return absent(operation);
    }
    if let Some(lock) = lease(&base)? {
        if !create {
            return absent(operation);
        }
        Session::new(&opts.root, base, lock, op).map(Outcome::Launch)
    } else {
        if opts.snapshot.is_some() {
            return Err(invalid(
                "An existing window cannot change its snapshot destination",
            ));
        }
        control_when_ready(&base, op).map(Outcome::Complete)
    }
}

/// A registered worker and the host use their existing, per-launch work
/// directory. Only the two channel files enter the private root.
pub fn worker(root: &Path, work: &Path, op: Operation) -> Result<Session> {
    ensure_private_dir(work)?;
    if !work.is_absolute() || work.symlink_metadata()?.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(invalid("Expected a private worker directory"));
    }
    let base = work.join("window");
    let lock = lease(&base)?.ok_or_else(|| invalid("Resident worker already running"))?;
    Session::new(root, base, lock, op)
}

pub fn control_worker(work: &Path, op: Operation) -> Result<&'static str> {
    control_when_ready(&work.join("window"), op)
}

fn control_when_ready(base: &Path, op: Operation) -> Result<&'static str> {
    let start = Instant::now();
    while !base.with_extension("request").try_exists()? {
        if matches!(op, Operation::Status | Operation::Prepare) {
            return Ok("pending");
        }
        if start.elapsed() >= Duration::from_secs(10) {
            return Err(ArtError::Timeout("Resident worker did not start".into()));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    control(base, op)
}

fn absent(operation: Option<Operation>) -> Result<Outcome> {
    match operation {
        None => Ok(Outcome::Cold),
        Some(Operation::Status) => Ok(Outcome::Complete("stopped")),
        _ => Err(invalid("No matching resident launch")),
    }
}

fn control(base: &Path, op: Operation) -> Result<&'static str> {
    let request = open(&base.with_extension("request"), true)?;
    // Serialize callers. An acknowledgement for a previous show must never
    // satisfy the next request, even if the operation is identical.
    match request.try_lock() {
        Ok(()) => (),
        Err(fs::TryLockError::WouldBlock) => {
            return if matches!(op, Operation::Status | Operation::Prepare) {
                Ok("pending")
            } else {
                Err(invalid("Window command already pending"))
            };
        }
        Err(fs::TryLockError::Error(err)) => return Err(err.into()),
    }
    let reply = open(&base.with_extension("reply"), false)?;
    let previous = Request::read(&request)?;
    let (action, result) = match op {
        Operation::Open => (Action::Show, "presented"),
        Operation::Hide => (Action::Hide, "hidden"),
        Operation::Stop => (Action::Stop, "stopped"),
        Operation::Prepare | Operation::Status => {
            let status = if Request::read(&reply).ok() == Some(previous) {
                match previous.action {
                    Action::Prepare => "prepared",
                    Action::Show => "presented",
                    Action::Hide => "hidden",
                    Action::Stop => "stopping",
                }
            } else {
                "pending"
            };
            return Ok(status);
        }
    };
    let next = previous.next(action);
    next.write(&request)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if op != Operation::Stop && Request::read(&reply).ok() == Some(next) {
            return Ok(result);
        }
        if lease(base)?.is_some() {
            return if op == Operation::Stop {
                Ok(result)
            } else {
                Err(invalid("Resident app exited before acknowledgement"))
            };
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Err(ArtError::Timeout("Resident app did not respond".into()))
}

impl Session {
    fn new(root: &Path, base: PathBuf, lock: AdvisoryLock, operation: Operation) -> Result<Self> {
        let action = match operation {
            Operation::Prepare => Action::Prepare,
            Operation::Open => Action::Show,
            _ => return Err(invalid("Invalid initial window operation")),
        };
        let (bridge, preload) = resolve_bridge(root)?;
        let session = Self {
            _lease: lock,
            base,
            bridge,
            preload,
        };
        atomic_write_file(&session.base.with_extension("reply"), &[0; 8], 0o600, false)?;
        atomic_write_file(
            &session.base.with_extension("request"),
            &Request::first(action).bytes(),
            0o600,
            false,
        )?;
        Ok(session)
    }

    pub(crate) fn configure(
        &self,
        env: &mut BTreeMap<String, String>,
        ro: &mut Vec<String>,
        rw: &mut Vec<String>,
    ) {
        let request = self.base.with_extension("request").display().to_string();
        let reply = self.base.with_extension("reply").display().to_string();
        ro.push(self.bridge.display().to_string());
        ro.push(request.clone());
        rw.push(reply.clone());
        env.insert(REQUEST.into(), request);
        env.insert(REPLY.into(), reply);
        // ART needs the same trusted library in the framework class loader
        // for its JNI exports. Do not search an app's native split directory.
        env.insert(
            shiraz_types::window::BRIDGE.into(),
            self.bridge.display().to_string(),
        );
    }

    pub(crate) fn preload(&self, env: &mut BTreeMap<String, String>) {
        let value = env.entry("LD_PRELOAD".into()).or_default();
        if !value.is_empty() {
            value.push(':');
        }
        value.push_str(&self.preload);
    }
}

/// Source trees install this alongside the other Android libraries.
/// A Cargo release build also places it next to the executable.
pub fn bridge_path(root: &Path) -> Result<PathBuf> {
    Ok(resolve_bridge(root)?.0)
}

fn resolve_bridge(root: &Path) -> Result<(PathBuf, String)> {
    const FILE: &str = "libshiraz-warm-pool.so";
    let installed = root.join("build").join(FILE);
    let in_build = installed.is_file();
    let path = if in_build {
        installed
    } else {
        let sibling = std::env::current_exe()?.with_file_name(FILE);
        if !sibling.is_file() {
            return Err(invalid(
                "Resident launches require libshiraz-warm-pool.so in build/ or beside the CLI",
            ));
        }
        sibling
    };
    let path = path.canonicalize()?;
    // Only the installed bridge has a guaranteed entry in the ART loader
    // search path. Keep the canonical path for the sandbox and JNI.
    let preload = match path.to_str() {
        Some(s) if !s.contains([' ', ':']) => s,
        Some(s) if in_build && !s.contains([':', ';']) => FILE,
        _ => return Err(invalid("Unsupported resident bridge path")),
    }
    .to_owned();
    Ok((path, preload))
}

impl Drop for Session {
    fn drop(&mut self) {
        for suffix in ["request", "reply"] {
            let _ = fs::remove_file(self.base.with_extension(suffix));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resident_keeps_absolute_jni_path_and_preloads_by_name_in_spaced_build_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Shiraz runtime");
        let file = "libshiraz-warm-pool.so";
        let bridge = root.join("build").join(file);
        fs::create_dir_all(bridge.parent().unwrap()).unwrap();
        fs::write(&bridge, b"stub").unwrap();
        let (resolved, preload) = resolve_bridge(&root).unwrap();
        assert_eq!(resolved, bridge.canonicalize().unwrap());
        assert_eq!(preload, file);
    }
}

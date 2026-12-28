// SPDX-License-Identifier: GPL-3.0-only
//! Keep one SDK in memory for the daemon. Independent Linux launchers can
//! also share a private host copy. Only a fresh read-only copy of its payload
//! is staged in the sandbox. Never read executable code back from guest data.

use super::{BTreeMap, Digest, PathBuf, Result, SdkLevel, Sha256, build};
use crate::host_cache::{Key, directory, read, write};
use std::sync::{Arc, Mutex};

fn key(framework: &[u8], sdk: SdkLevel, charging: bool) -> Key {
    Sha256::new()
        .chain_update(env!("SHIRAZ_SDK_GENERATOR"))
        .chain_update(sdk.level().to_le_bytes())
        .chain_update([charging as u8])
        .chain_update(framework)
        .finalize()
        .into()
}

fn location(env: &BTreeMap<String, String>, sdk: SdkLevel) -> Option<PathBuf> {
    let dir = directory(env, "sdk")?;
    Some(dir.join(format!("sdk-{sdk}.bin")))
}

/// A daemon can have the overlay in memory while the worker's disk cache
/// is absent, e.g. after AOT compilation or a cache cleanup.
#[cfg(target_os = "linux")]
pub(super) fn prewarm(
    framework: &[u8],
    sdk: SdkLevel,
    charging: bool,
    env: &BTreeMap<String, String>,
) -> Result<()> {
    let Some(path) = location(env, sdk) else {
        return Ok(());
    };
    let key = key(framework, sdk, charging);
    if read(&path, &key).is_none() {
        let bytes = overlay(framework, sdk, charging, None)?;
        write(&path, &key, &bytes);
    }
    Ok(())
}

pub(super) fn overlay(
    framework: &[u8],
    sdk: SdkLevel,
    charging: bool,
    env: Option<&BTreeMap<String, String>>,
) -> Result<Arc<[u8]>> {
    static MEMORY: Mutex<Option<(Key, Arc<[u8]>)>> = Mutex::new(None);
    let key = key(framework, sdk, charging);
    let mut memory = MEMORY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached, dex)) = memory.as_ref()
        && *cached == key
    {
        return Ok(Arc::clone(dex));
    }
    let path = env.and_then(|env| location(env, sdk));
    let dex = if let Some(hit) = path.as_deref().and_then(|p| read(p, &key)) {
        hit
    } else {
        let bytes = build(framework, sdk, charging, None)?;
        if let Some(path) = path {
            write(&path, &key, &bytes);
        }
        bytes.into()
    };
    *memory = Some((key, Arc::clone(&dex)));
    Ok(dex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_overlay_input_affects_the_key() {
        let sdk = SdkLevel::default();
        let original = key(b"framework", sdk, false);
        for other in [
            key(b"framework2", sdk, false),
            key(b"framework", SdkLevel::try_from(27).unwrap(), false),
            key(b"framework", sdk, true),
        ] {
            assert_ne!(original, other);
        }
    }
}

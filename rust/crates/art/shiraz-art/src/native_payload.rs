// SPDX-License-Identifier: GPL-3.0-only
//! Write the common APK reader's validated ELF selection to a private ART directory.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use sha2::{Digest, Sha256 as Sha256Hasher};
use shiraz_apk::MAX_NATIVE_ENTRY;
pub use shiraz_apk::native::RESERVED_NATIVE_LIBS as RESERVED;
use shiraz_apk::native::visit_native_libraries;

use crate::error::{ArtError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedNativeLib {
    pub name: String,
    pub apk_entry: String,
    pub bytes: u64,
    pub sha256: String,
}

fn format_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

struct CleanupDir<'a> {
    path: &'a Path,
    armed: bool,
}

impl Drop for CleanupDir<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_dir_all(self.path);
        }
    }
}

/// Extracts bounded architecture-matched ELF64 `ET_DYN` shared libraries from `apk` into `destination`.
pub fn extract_native(
    apk: &Path,
    destination: &Path,
    architecture: &str,
    max_native_entry: Option<u64>,
) -> Result<Vec<ExtractedNativeLib>> {
    let (abi, machine): (&str, u16) = match architecture {
        "x86_64" => ("x86_64", 62),
        "aarch64" => ("arm64-v8a", 183),
        _ => {
            return Err(ArtError::Format(
                "Unsupported native payload architecture".to_owned(),
            ));
        }
    };
    let cap = max_native_entry.unwrap_or(MAX_NATIVE_ENTRY);

    if destination.symlink_metadata().is_ok() {
        return Err(ArtError::Format(
            "Native library destination must be new".to_owned(),
        ));
    }

    let file = File::open(apk)?;
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(destination)?;
    let mut cleanup = CleanupDir {
        path: destination,
        armed: true,
    };
    let mut result = Vec::new();
    visit_native_libraries(BufReader::new(file), abi, machine, cap, |library| {
        std::fs::write(destination.join(&library.name), &library.data)?;
        result.push(ExtractedNativeLib {
            name: library.name,
            apk_entry: library.apk_entry,
            bytes: library.data.len() as u64,
            sha256: format_lower_hex(&Sha256Hasher::digest(&library.data)),
        });
        Ok(())
    })?;

    cleanup.armed = false;
    Ok(result)
}

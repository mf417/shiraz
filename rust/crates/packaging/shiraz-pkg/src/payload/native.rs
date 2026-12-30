// SPDX-License-Identifier: GPL-3.0-only
//! ABI selection and bounded ELF extraction for every package format.

use std::io::Cursor;

pub use shiraz_apk::MAX_NATIVE_ENTRY as MAX_NATIVE_ENTRY_SIZE;
use shiraz_apk::native::visit_native_libraries;
pub use shiraz_apk::native::{MAX_NATIVE_COUNT, MAX_NATIVE_TOTAL_SIZE};

use crate::{PkgError, Result};

/// Return `true` when an x86_64 host must use Digitalis to run an `arm64-v8a`-only APK.
pub fn needs_digitalis(native_abis: &[String], architecture: &str) -> bool {
    architecture == "x86_64"
        && !native_abis.is_empty()
        && !native_abis.iter().any(|abi| abi == "x86_64")
        && native_abis.iter().any(|abi| abi == "arm64-v8a")
}

/// Validate target architecture and return `(android_abi, elf_e_machine)`.
pub fn target_abi_and_machine(architecture: &str) -> Result<(&'static str, u16)> {
    match architecture {
        "x86_64" => Ok(("x86_64", 62)),
        "aarch64" => Ok(("arm64-v8a", 183)),
        other => Err(PkgError::UnsupportedArchitecture(other.to_owned())),
    }
}

/// Extract architecture-matching native `.so` libraries from an APK in memory.
pub fn extract_apk_native_libs(
    apk_bytes: &[u8],
    candidate_abi: &str,
    expected_machine: u16,
) -> Result<Vec<(String, Vec<u8>)>> {
    let mut libraries = Vec::new();
    visit_native_libraries(
        Cursor::new(apk_bytes),
        candidate_abi,
        expected_machine,
        MAX_NATIVE_ENTRY_SIZE,
        |library| {
            libraries.push((library.name, library.data));
            Ok(())
        },
    )?;
    Ok(libraries)
}

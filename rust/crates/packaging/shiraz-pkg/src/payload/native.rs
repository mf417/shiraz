// SPDX-License-Identifier: GPL-3.0-only
//! ABI selection and bounded ELF extraction for every package format.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};

use zip::ZipArchive;

use crate::{PkgError, Result, is_valid_elf_so, is_valid_native_so_name};

/// Maximum permitted single native `.so` entry size (256 MiB).
pub const MAX_NATIVE_ENTRY_SIZE: u64 = 256 << 20;
/// Maximum permitted total native payload size (512 MiB).
pub const MAX_NATIVE_TOTAL_SIZE: u64 = 512 << 20;
/// Maximum number of native `.so` libraries extracted from an APK.
pub const MAX_NATIVE_COUNT: usize = 64;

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
    let prefix = format!("lib/{candidate_abi}/");
    let mut archive = ZipArchive::new(Cursor::new(apk_bytes))?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut total_bytes = 0u64;

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();
        let Some(basename) = name.strip_prefix(&prefix) else {
            continue;
        };
        // The ZIP type must be a regular file or unspecified (DOS archives).
        if !matches!(
            entry.unix_mode().unwrap_or_default() & 0o170000,
            0 | 0o100000
        ) || basename.contains('/')
            || !is_valid_native_so_name(basename)
        {
            return Err(PkgError::InvalidInput(format!(
                "unsupported native library name: {basename}"
            )));
        }
        if !seen.insert(basename.to_owned()) {
            return Err(PkgError::InvalidInput(format!(
                "duplicate native library: {basename}"
            )));
        }
        if seen.len() > MAX_NATIVE_COUNT {
            return Err(PkgError::SizeLimit(format!(
                "native library count exceeds {MAX_NATIVE_COUNT}"
            )));
        }
        if entry.size() > MAX_NATIVE_ENTRY_SIZE {
            return Err(PkgError::SizeLimit(format!(
                "native library {basename} exceeds {MAX_NATIVE_ENTRY_SIZE} bytes"
            )));
        }
        let mut data = Vec::with_capacity(entry.size().min(1024 * 1024) as usize);
        entry
            .by_ref()
            .take(MAX_NATIVE_ENTRY_SIZE + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 != entry.size() {
            return Err(PkgError::InvalidArchive(format!(
                "size mismatch for {basename}"
            )));
        }
        if data.len() as u64 > MAX_NATIVE_ENTRY_SIZE {
            return Err(PkgError::SizeLimit(format!(
                "native library {basename} exceeds {MAX_NATIVE_ENTRY_SIZE} bytes"
            )));
        }
        total_bytes = total_bytes.saturating_add(data.len() as u64);
        if total_bytes > MAX_NATIVE_TOTAL_SIZE {
            return Err(PkgError::SizeLimit(format!(
                "native payload exceeds {MAX_NATIVE_TOTAL_SIZE} bytes"
            )));
        }
        if !is_valid_elf_so(&data, expected_machine) {
            return Err(PkgError::UnsupportedArchitecture(format!(
                "native library {basename} does not match ELF machine {expected_machine}"
            )));
        }
        shiraz_apk::inspect_elf(&data)?;
        out.push((basename.to_owned(), data));
    }
    Ok(out)
}

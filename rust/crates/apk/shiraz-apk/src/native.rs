// SPDX-License-Identifier: GPL-3.0-only
//! Select the same bounded set of Android libraries for ART and packaged applications.

use std::io::{self, Read, Seek};

use crate::dex::is_native_sidecar;
use crate::{ApkError, BoundedZip, MAX_NATIVE_ENTRY, Result, inspect_elf};

/// Number of entries in one ABI directory, including non-ELF data sidecars.
pub const MAX_NATIVE_COUNT: usize = 512;
/// Maximum expanded payload for one ABI, independent of the overall APK limit.
pub const MAX_NATIVE_TOTAL_SIZE: u64 = 512 << 20;

/// Reserved Android NDK / host SONAMEs that must never be bundled from an untrusted APK.
pub const RESERVED_NATIVE_LIBS: [&str; 10] = [
    "libc.so",
    "libdl.so",
    "libm.so",
    "liblog.so",
    "libandroid.so",
    "libjnigraphics.so",
    "libEGL.so",
    "libGLESv2.so",
    "libGLESv3.so",
    "libstdc++.so",
];

/// True when `name` matches `^lib[A-Za-z0-9_+.-]+\.so$` and is not a reserved NDK/host library.
pub fn is_valid_native_so_name(name: &str) -> bool {
    if !name.starts_with("lib") || !name.ends_with(".so") || name.len() <= 6 {
        return false;
    }
    if RESERVED_NATIVE_LIBS.contains(&name) {
        return false;
    }
    name[3..name.len() - 3]
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'.' | b'-'))
}

/// True when `data` begins with a valid 64-bit little-endian ELF shared-object header for `machine`.
pub fn is_valid_elf_so(data: &[u8], expected_machine: u16) -> bool {
    if data.len() < 20 || &data[..6] != b"\x7fELF\x02\x01" {
        return false;
    }
    let e_type = u16::from_le_bytes([data[16], data[17]]);
    let e_machine = u16::from_le_bytes([data[18], data[19]]);
    e_type == 3 && e_machine == expected_machine
}

/// Tracks only the native portion of an APK or a packaged runtime overlay.
#[derive(Default)]
pub struct NativeBudget {
    entries: usize,
    bytes: u64,
}

impl NativeBudget {
    /// Reserve an entry before decompression. Readers must enforce its exact length.
    pub fn reserve(&mut self, size: u64) -> Result<()> {
        if self.entries >= MAX_NATIVE_COUNT {
            return Err(ApkError::Format(format!(
                "native library count exceeds {MAX_NATIVE_COUNT}"
            )));
        }
        if size > MAX_NATIVE_ENTRY {
            return Err(ApkError::Format(format!(
                "native library exceeds {MAX_NATIVE_ENTRY} bytes"
            )));
        }
        if size > MAX_NATIVE_TOTAL_SIZE - self.bytes {
            return Err(ApkError::Format(format!(
                "native payload exceeds {MAX_NATIVE_TOTAL_SIZE} bytes"
            )));
        }
        self.entries += 1;
        self.bytes += size;
        Ok(())
    }
}

/// A regular file with a safe basename and a validated ELF for the requested machine.
pub struct NativeLibrary {
    pub name: String,
    pub apk_entry: String,
    pub data: Vec<u8>,
}

/// Validate the complete selection before inflating entries. Deliver one verified
/// library at a time so the disk extractor never needs the whole payload in RAM.
/// Callers must discard partial output on error.
pub fn visit_native_libraries(
    reader: impl Read + Seek,
    abi: &str,
    machine: u16,
    max_entry: u64,
    mut emit: impl FnMut(NativeLibrary) -> io::Result<()>,
) -> Result<()> {
    let mut archive = BoundedZip::open(reader, false)?;
    let prefix = format!("lib/{abi}/");
    let mut budget = NativeBudget::default();
    let mut selected = Vec::new();
    for entry in archive.entries() {
        let Some(name) = entry.name.strip_prefix(&prefix) else {
            continue;
        };
        if entry.name.ends_with('/') {
            continue;
        }
        if !is_valid_native_so_name(name) {
            return Err(ApkError::Format(format!(
                "unsupported native library name: {name}"
            )));
        }
        if entry.size > max_entry {
            return Err(ApkError::Format(format!(
                "native library {name} exceeds {max_entry} bytes"
            )));
        }
        budget.reserve(entry.size)?;
        selected.push(entry.clone());
    }
    for entry in &selected {
        archive.require_regular_file(entry)?;
    }
    for entry in selected {
        let data = archive.read_by_meta(&entry, entry.size)?;
        if data.len() as u64 != entry.size {
            return Err(ApkError::Format(format!(
                "size mismatch for {}",
                entry.name
            )));
        }
        // Sidecars count against both limits. Leave them in the original APK
        // and never present a nested DEX archive to the dynamic linker.
        if is_native_sidecar(&data) {
            continue;
        }
        let name = &entry.name[prefix.len()..];
        if data.len() < 64 || !is_valid_elf_so(&data, machine) {
            return Err(ApkError::Elf(format!(
                "native library {name} does not match ELF machine {machine}"
            )));
        }
        inspect_elf(&data)?;
        emit(NativeLibrary {
            name: name.to_owned(),
            apk_entry: entry.name,
            data,
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_count_and_byte_limits_are_independent() {
        let mut count = NativeBudget::default();
        for _ in 0..MAX_NATIVE_COUNT {
            count.reserve(1).unwrap();
        }
        assert!(count.reserve(1).is_err());

        let mut bytes = NativeBudget::default();
        assert!(bytes.reserve(MAX_NATIVE_ENTRY + 1).is_err());
        bytes.reserve(MAX_NATIVE_ENTRY).unwrap();
        bytes
            .reserve(MAX_NATIVE_TOTAL_SIZE - MAX_NATIVE_ENTRY)
            .unwrap();
        assert!(bytes.reserve(1).is_err());
    }
}

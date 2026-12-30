// SPDX-License-Identifier: GPL-3.0-only
//! Unified packager for AppImage (`SHIRAZ01`), Flatpak, macOS `.app`, Windows portable/MSIX, and `.deb`.
//!
//! Archive builders and manifest generators are shared between the CLI and
//! WebAssembly. File-system adapters are compiled only for native targets.

#![forbid(unsafe_code)]

pub mod appimage;
pub mod deb;
#[cfg(not(target_arch = "wasm32"))]
pub mod files;
pub mod flatpak;
pub mod macos_bundle;
pub mod payload;
pub mod windows_msix;

use sha2::{Digest, Sha256};

/// Shared by the native and WebAssembly input adapters.
pub const MAX_BASE_BYTES: usize = 768 << 20;
pub const MAX_APK_BYTES: usize = 512 << 20;

pub use shiraz_apk::native::{is_valid_elf_so, is_valid_native_so_name};

/// Reserved Android NDK and host library names.
pub const RESERVED_NATIVE_LIBS: &[&str] = &shiraz_apk::native::RESERVED_NATIVE_LIBS;

/// Errors returned by `shiraz-pkg` archive builders, codecs, and manifest generators.
#[derive(Debug, thiserror::Error)]
pub enum PkgError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("invalid SHIRAZ01 footer: {0}")]
    InvalidFooter(String),
    #[error("checksum mismatch for {field}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
    #[error("size limit exceeded: {0}")]
    SizeLimit(String),
    #[error("unsupported architecture: {0}")]
    UnsupportedArchitecture(String),
    #[error("invalid archive: {0}")]
    InvalidArchive(String),
    #[error("unsafe archive path: {0}")]
    UnsafePath(String),
    #[error(transparent)]
    Apk(#[from] shiraz_apk::ApkError),
    #[error(transparent)]
    Ostree(#[from] shiraz_ostree::OstreeError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, PkgError>;

/// Compute the SHA-256 digest of `bytes`.
pub fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(bytes);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Encode `bytes` as lowercase hexadecimal.
pub fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Compute the lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_lower(&sha256_bytes(bytes))
}

/// Constant-time comparison for 32-byte SHA-256 digests.
pub(crate) fn constant_time_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Escape backslashes and newlines for Java-style `.properties` files.
pub fn property_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escape XML special characters for plist and manifest generation.
pub fn xml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Validate a simple `X.Y.Z` semantic version string.
pub fn is_valid_semver(version: &str) -> bool {
    let mut parts = version.split('.');
    let (Some(a), Some(b), Some(c), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    !a.is_empty()
        && !b.is_empty()
        && !c.is_empty()
        && a.bytes().all(|x| x.is_ascii_digit())
        && b.bytes().all(|x| x.is_ascii_digit())
        && c.bytes().all(|x| x.is_ascii_digit())
}

/// Normalize a relative archive path, rejecting absolute paths and `..` traversal components.
pub(crate) fn clean_relative_path(raw: &str) -> Result<String> {
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(PkgError::UnsafePath(raw.to_owned()));
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in normalized.split('/') {
        match seg {
            "" | "." => continue,
            ".." => return Err(PkgError::UnsafePath(raw.to_owned())),
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err(PkgError::UnsafePath(raw.to_owned()));
    }
    Ok(parts.join("/"))
}

/// Convert a package name to a human-friendly display title.
pub fn default_app_title(package: &str) -> String {
    if package.starts_with("net.osmand") {
        return "OsmAnd".to_owned();
    }
    let tail = package.rsplit('.').next().unwrap_or(package);
    let mut words = Vec::new();
    for word in tail.split('_').filter(|w| !w.is_empty()) {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            let mut title_word = String::with_capacity(word.len());
            title_word.extend(first.to_uppercase());
            title_word.push_str(chars.as_str());
            words.push(title_word);
        }
    }
    if words.is_empty() {
        package.to_owned()
    } else {
        words.join(" ")
    }
}

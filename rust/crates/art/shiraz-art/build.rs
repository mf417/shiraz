// SPDX-License-Identifier: GPL-3.0-only
//! Keep SDK code and launch reports in sync with their respective producers,
//! even when the package version does not change between edits.

use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

fn fingerprint(hash: &mut Sha256, path: &Path) -> io::Result<()> {
    if path.is_dir() {
        let mut children = fs::read_dir(path)?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<io::Result<Vec<_>>>()?;
        children.sort_unstable();
        for child in children {
            if matches!(
                child.file_name().and_then(|f| f.to_str()),
                Some("tests" | "tests.rs")
            ) {
                continue;
            }
            if child.is_dir() || child.extension().is_some_and(|ext| ext == "rs") {
                fingerprint(hash, &child)?;
            }
        }
    } else {
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update([0]);
        hash.update(Sha256::digest(fs::read(path)?));
    }
    Ok(())
}

fn generation(name: &str, inputs: &[&str]) -> io::Result<()> {
    let mut hash = Sha256::new();
    for path in inputs.iter().copied().chain([
        "../../core/shiraz-types/src/android.rs",
        "../../../Cargo.lock",
    ]) {
        println!("cargo:rerun-if-changed={path}");
        fingerprint(&mut hash, Path::new(path))?;
    }
    println!("cargo:rustc-env={name}={:x}", hash.finalize());
    Ok(())
}

fn main() -> io::Result<()> {
    generation(
        "SHIRAZ_SDK_GENERATOR",
        &["src/managed_sdk", "src/managed_sdk.rs"],
    )?;
    generation(
        "SHIRAZ_INSPECT_GENERATOR",
        &[
            "../../apk/shiraz-apk/src",
            "src/launch_input.rs",
            "src/native_payload.rs",
            "src/split_apks.rs",
        ],
    )
}

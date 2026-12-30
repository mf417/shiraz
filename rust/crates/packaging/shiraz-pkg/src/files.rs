// SPDX-License-Identifier: GPL-3.0-only
//! Native I/O for the in-memory builders. Reject oversized files before
//! allocation and keep a partial package invisible to its eventual consumer.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use crate::{PkgError, Result};

pub fn read_input(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(PkgError::InvalidInput(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    let too_large = || PkgError::SizeLimit(format!("{} exceeds {limit} bytes", path.display()));
    if metadata.len() > limit as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

pub fn write_package(path: &Path, data: &[u8], executable: bool) -> Result<()> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        tmp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    tmp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

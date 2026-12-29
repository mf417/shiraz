// SPDX-License-Identifier: GPL-3.0-only
//! Select a host Mesa driver without putting host libc ahead of the AppImage loader.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

pub struct HostMesa {
    vendor: Vendor,
    pub drivers: PathBuf,
    pub search: Vec<PathBuf>,
}

enum Vendor {
    Manifest(PathBuf),
    Library(PathBuf),
}

fn store_file(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    path.starts_with("/nix/store").then_some(path)
}

fn read_bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

impl HostMesa {
    pub fn detect(nodes: &[PathBuf]) -> Option<Self> {
        let roots = [
            Path::new("/usr/lib").join(crate::arch::MULTIARCH),
            PathBuf::from("/usr/lib64"),
            PathBuf::from("/usr/lib"),
        ];
        for node in nodes {
            if File::options().read(true).write(true).open(node).is_err() {
                continue;
            }
            if Path::new("/run/opengl-driver").is_dir() {
                return Self::nix();
            }
            let Some(name) = node.file_name() else {
                continue;
            };
            let Ok(link) =
                std::fs::read_link(Path::new("/sys/class/drm").join(name).join("device/driver"))
            else {
                continue;
            };
            if let Some(driver) = link.file_name().and_then(|s| s.to_str())
                && let Some(host) = Self::system(&roots, driver)
            {
                return Some(host);
            }
        }
        None
    }

    fn system(roots: &[PathBuf], driver: &str) -> Option<Self> {
        // A swrast-only installation or a proprietary driver is not evidence
        // that the Mesa hardware path is available.
        let modules: &[&str] = match driver {
            "amdgpu" => &["radeonsi"],
            "radeon" => &["r600", "r300"],
            "i915" => &["iris", "crocus", "i965", "i915"],
            "xe" => &["iris"],
            "nouveau" => &["nouveau"],
            "virtio_gpu" => &["virtio_gpu"],
            "msm" | "msm_drm" => &["msm", "kgsl"],
            "panfrost" | "panthor" => &["panfrost"],
            "v3d" => &["v3d"],
            _ => return None,
        };
        roots.iter().find_map(|dir| {
            let library = dir.join("libEGL_mesa.so.0");
            let drivers = dir.join("dri");
            if !library.is_file()
                || !modules
                    .iter()
                    .any(|m| drivers.join(format!("{m}_dri.so")).is_file())
            {
                return None;
            }
            Some(Self {
                vendor: Vendor::Library(library),
                drivers,
                search: Vec::new(),
            })
        })
    }

    pub fn manifest(&self, work: &Path) -> Result<PathBuf, String> {
        match &self.vendor {
            Vendor::Manifest(file) => Ok(file.clone()),
            Vendor::Library(library) => {
                // A system GLVND manifest usually names only a soname. In an
                // AppImage that resolves to bundled Mesa, mismatching host DRI.
                let path = work.join("tmp/host-mesa.json");
                let json = serde_json::json!({"file_format_version":"1.0.0","ICD":{"library_path":library}});
                shiraz_platform::lock::atomic_write_private(&path, json.to_string().as_bytes())
                    .map_err(|e| format!("write host EGL manifest: {e}"))?;
                Ok(path)
            }
        }
    }

    fn nix() -> Option<Self> {
        let driver = Path::new("/run/opengl-driver");
        let vendor = store_file(&driver.join("share/glvnd/egl_vendor.d/50_mesa.json"))?;
        let drivers = store_file(&driver.join("lib/dri"))?;
        let mesa = store_file(&driver.join("lib/libEGL_mesa.so.0"))?;
        let icd: serde_json::Value = serde_json::from_slice(&read_bounded(&vendor, 65536)?).ok()?;
        if store_file(Path::new(icd["ICD"]["library_path"].as_str()?))? != mesa {
            return None;
        }

        // The bundled Wayland client can lack symbols required by newer Mesa.
        // Use the driver's own dependencies. Never choose an arbitrary package
        // from the store or put a second glibc ahead of the bundled loader.
        let paths = shiraz_apk::elf::dynamic_search_path(&read_bounded(&mesa, 8 << 20)?).ok()??;
        let mut search = Vec::new();
        for dir in std::env::split_paths(&paths).filter(|p| p.starts_with("/nix/store")) {
            let Some(dir) = store_file(&dir) else {
                continue;
            };
            if !dir.join("libc.so.6").exists()
                && ["libwayland-client.so.0", "libdrm.so.2", "libgbm.so.1"]
                    .iter()
                    .any(|name| dir.join(name).is_file())
                && !search.contains(&dir)
            {
                search.push(dir);
            }
        }
        Some(Self {
            vendor: Vendor::Manifest(vendor),
            drivers,
            search,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn host_driver_requires_matching_module_and_keeps_bundled_loader() {
        let work = tempfile::tempdir().unwrap();
        let root = work.path();
        fs::create_dir(root.join("tmp")).unwrap();
        let roots = [root.join("lib64"), root.join("lib")];
        let lib = &roots[1];
        fs::create_dir_all(lib.join("dri")).unwrap();
        fs::write(lib.join("dri/swrast_dri.so"), []).unwrap();
        fs::write(lib.join("libEGL_mesa.so.0"), []).unwrap();
        assert!(HostMesa::system(&roots, "i915").is_none());
        fs::write(lib.join("dri/iris_dri.so"), []).unwrap();
        assert!(HostMesa::system(&roots, "amdgpu").is_none());
        assert!(HostMesa::system(&roots, "nvidia").is_none());
        let host = HostMesa::system(&roots, "i915").unwrap();
        assert!(host.search.is_empty());
        assert_eq!(host.drivers, lib.join("dri"));
        let manifest = fs::read(host.manifest(root).unwrap()).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        assert_eq!(
            json["ICD"]["library_path"],
            lib.join("libEGL_mesa.so.0").to_str().unwrap()
        );
        fs::remove_file(lib.join("libEGL_mesa.so.0")).unwrap();
        assert!(HostMesa::system(&roots, "xe").is_none());
        assert!(HostMesa::detect(&[]).is_none());
    }
}

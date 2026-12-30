// SPDX-License-Identifier: GPL-3.0-only
//! One APK, ABI and launcher selection for native packages and the browser.

use serde::{Deserialize, Serialize};
use shiraz_apk::dex::inspect_staged_apk;
use shiraz_apk::{BoundedZip, application_metadata_from_reader, fast_resolve_label_from_reader};
use shiraz_types::{Sha256, is_valid_java_name};
use std::io::Cursor;

mod native;
use crate::{PkgError, Result, is_valid_semver, property_escape};
pub use native::{
    MAX_NATIVE_COUNT, MAX_NATIVE_ENTRY_SIZE, MAX_NATIVE_TOTAL_SIZE, extract_apk_native_libs,
    needs_digitalis, target_abi_and_machine,
};

/// Launch properties derived from a bounded APK and a selected runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchMetadata {
    pub package: String,
    pub application: String,
    pub activity: String,
    pub version: String,
    pub apk_version: Option<String>,
    pub apk_sha256: String,
    pub architecture: String,
    pub native: bool,
    pub native_abi: String,
    pub digitalis: bool,
    pub aot: bool,
    pub title: String,
    pub application_properties: String,
}

/// Format canonical `usr/share/shiraz/launch.properties` text.
pub fn build_launch_properties(meta: &LaunchMetadata) -> String {
    format!(
        "activity={}\naot={}\napplication={}\ndigitalis={}\nnative={}\nnative_abi={}\npackage={}\nsha256={}\nversion={}\n",
        property_escape(&meta.activity),
        meta.aot,
        property_escape(&meta.application),
        meta.digitalis,
        meta.native,
        property_escape(&meta.native_abi),
        property_escape(&meta.package),
        property_escape(&meta.apk_sha256),
        property_escape(&meta.version),
    )
}

/// The same checked input feeds AppImage, Flatpak, sidecar and in-browser launches.
pub struct ApkPayload {
    pub meta: LaunchMetadata,
    pub min_sdk: u32,
    pub native_libs: Vec<(String, Vec<u8>)>,
}

impl ApkPayload {
    /// Browser and desktop packages carry the same SDK as the bundled framework.
    pub fn prepare(
        apk_bytes: &[u8],
        architecture: &str,
        version: &str,
        name: Option<&str>,
        allow_digitalis: bool,
    ) -> Result<Self> {
        Self::prepare_for_api(
            apk_bytes,
            architecture,
            version,
            name,
            allow_digitalis,
            u32::from(shiraz_types::android::API_LEVEL),
        )
    }

    /// The source packager can explicitly target the SDK reported by its framework tool.
    pub fn prepare_for_api(
        apk_bytes: &[u8],
        architecture: &str,
        version: &str,
        name: Option<&str>,
        allow_digitalis: bool,
        runtime_api: u32,
    ) -> Result<Self> {
        if !is_valid_semver(version) {
            return Err(PkgError::InvalidInput(format!(
                "invalid semver version: {}",
                version
            )));
        }
        let (abi, machine) = target_abi_and_machine(architecture)?;
        // Use the runtime's validation pass. Only the inspect and plan commands
        // need a sorted inventory of every referenced method and field.
        let archive = BoundedZip::open(Cursor::new(apk_bytes), true)?;
        let digest = Sha256::from_bytes(crate::sha256_bytes(apk_bytes));
        let report = inspect_staged_apk(archive, &digest, false)?;
        let manifest = &report.manifest;
        if manifest.application_enabled.as_deref() == Some("false") {
            return Err(PkgError::InvalidInput("APK application is disabled".into()));
        }
        let min_sdk = manifest
            .min_sdk
            .as_deref()
            .unwrap_or("1")
            .parse::<u32>()
            .map_err(|_| PkgError::InvalidInput("invalid APK minSdk".into()))?;
        if min_sdk > runtime_api {
            return Err(PkgError::InvalidInput(format!(
                "APK minSdk {min_sdk} exceeds runtime API {runtime_api}"
            )));
        }
        let package = manifest.package.clone();
        let application = manifest
            .application_class
            .clone()
            .unwrap_or_else(|| "android.app.Application".to_owned());
        let activity = manifest
            .launcher_activities
            .first()
            .and_then(|l| l.target.clone())
            .ok_or_else(|| PkgError::InvalidInput("APK has no enabled launcher".to_owned()))?;
        if !is_valid_java_name(&package)
            || !is_valid_java_name(&application)
            || !is_valid_java_name(&activity)
        {
            return Err(PkgError::InvalidInput(
                "invalid APK component names".to_owned(),
            ));
        }

        let use_digitalis = needs_digitalis(&report.native_abis, architecture);
        let (selected_abi, selected_machine) = if use_digitalis {
            if !allow_digitalis {
                return Err(PkgError::UnsupportedArchitecture(
                    "APK has only arm64-v8a native libraries on x86_64; pass --digitalis"
                        .to_owned(),
                ));
            }
            ("arm64-v8a", 183u16)
        } else {
            (abi, machine)
        };

        let native_libs = if !report.native_abis.is_empty() {
            let libs = extract_apk_native_libs(apk_bytes, selected_abi, selected_machine)?;
            if libs.is_empty() {
                return Err(PkgError::UnsupportedArchitecture(format!(
                    "APK has no {selected_abi} native library candidate"
                )));
            }
            libs
        } else {
            Vec::new()
        };

        let mut cursor = Cursor::new(apk_bytes);
        let mut props = application_metadata_from_reader(&mut cursor, manifest, "", "")?;
        props.remove("sourceDir");
        props.remove("dataDir");
        let application_properties = shiraz_apk::application_metadata_properties(&props);

        let title = name
            .map(str::to_owned)
            .or_else(|| fast_resolve_label_from_reader(&mut Cursor::new(apk_bytes)).ok())
            .or_else(|| manifest.application_label.clone())
            .unwrap_or_else(|| crate::default_app_title(&package));

        let meta = LaunchMetadata {
            package,
            application,
            activity,
            version: version.to_owned(),
            apk_version: manifest.version_name.clone(),
            apk_sha256: report.apk_sha256,
            architecture: architecture.to_owned(),
            native: !native_libs.is_empty(),
            native_abi: if native_libs.is_empty() {
                String::new()
            } else {
                selected_abi.to_owned()
            },
            digitalis: use_digitalis,
            aot: false,
            title,
            application_properties,
        };

        Ok(Self {
            meta,
            min_sdk,
            native_libs,
        })
    }
}

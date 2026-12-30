// SPDX-License-Identifier: GPL-3.0-only
//! Package the static server and the self-contained Linux CLI together.

use std::path::{Path, PathBuf};

use clap::Args;
use shiraz_pkg::deb::{DebFile, build_deb_file, web_package};
use shiraz_pkg::files::read_input;

#[derive(Args)]
pub struct Options {
    #[arg(long)]
    web: PathBuf,
    #[arg(long)]
    cli: PathBuf,
    #[arg(long)]
    notices: PathBuf,
    #[arg(long)]
    output: PathBuf,
}

fn executable(path: &Path) -> super::Result<Vec<u8>> {
    let binary = read_input(path, 1200 << 20)?;
    let machine = match std::env::consts::ARCH {
        "x86_64" => 62u16,
        "aarch64" => 183u16,
        _ => return Err("Web packages support Linux x86_64 and aarch64".into()),
    };
    if binary.get(..6) != Some(b"\x7fELF\x02\x01")
        || binary.get(18..20) != Some(&machine.to_le_bytes())
    {
        return Err(format!("Expected a native ELF executable at {}", path.display()).into());
    }
    Ok(binary)
}

pub fn build(args: Options) -> super::Result<()> {
    let web = executable(&args.web)?;
    let cli = executable(&args.cli)?;
    if !cli.ends_with(b"SHIRAZ-LINUX-01!") {
        return Err("Expected the standalone CLI with its bundled runtime".into());
    }
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    let version = include_str!("../../../../VERSION").trim();
    let mut cfg = web_package(&format!("{version}-1"), arch, web, cli);
    let mut notices = include_bytes!("../../../../LICENSE").to_vec();
    notices.extend_from_slice(b"\nShiraz web dependencies\n");
    notices.extend(read_input(&args.notices, 64 << 20)?);
    cfg.extra_files.push(DebFile {
        path: "usr/share/doc/shiraz-web/copyright".into(),
        mode: 0o644,
        content: notices,
    });
    build_deb_file(&cfg, &args.output)?;
    Ok(())
}

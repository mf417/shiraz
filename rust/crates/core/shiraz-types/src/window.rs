// SPDX-License-Identifier: GPL-3.0-only
//! A single outstanding window operation and its acknowledgement. Each side
//! reads one fixed-size word at offset zero. No paths or input events travel
//! from the app to the host over this channel.

#[cfg(target_os = "linux")]
use std::{fs::File, io, os::unix::fs::FileExt};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Prepare,
    Open,
    Hide,
    Status,
    Stop,
}

pub const REQUEST: &str = "SHIRAZ_WINDOW_REQUEST";
pub const REPLY: &str = "SHIRAZ_WINDOW_REPLY";
pub const BRIDGE: &str = "SHIRAZ_WINDOW_BRIDGE";
pub const WORKER_DIR: &str = "SHIRAZ_RESIDENT_WORK";
pub const WORKER_MODE: &str = "SHIRAZ_RESIDENT_MODE";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Action {
    Prepare = 1,
    Show,
    Hide,
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Request {
    pub action: Action,
    sequence: u64,
}

impl Request {
    pub fn first(action: Action) -> Self {
        Self {
            action,
            sequence: 1,
        }
    }

    pub fn next(self, action: Action) -> Self {
        Self {
            action,
            sequence: (self.sequence + 1) & (u64::MAX >> 8),
        }
    }

    pub fn bytes(self) -> [u8; 8] {
        let word = (self.sequence << 8) | self.action as u64;
        word.to_le_bytes()
    }

    #[cfg(target_os = "linux")]
    pub fn write(self, file: &File) -> io::Result<()> {
        file.write_all_at(&self.bytes(), 0)
    }

    #[cfg(target_os = "linux")]
    pub fn read(file: &File) -> io::Result<Self> {
        let mut bytes = [0; 8];
        file.read_exact_at(&mut bytes, 0)?;
        let action = match bytes[0] {
            1 => Action::Prepare,
            2 => Action::Show,
            3 => Action::Hide,
            4 => Action::Stop,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Unknown window operation",
                ));
            }
        };
        Ok(Self {
            action,
            sequence: u64::from_le_bytes(bytes) >> 8,
        })
    }
}

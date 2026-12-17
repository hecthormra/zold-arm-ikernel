// SPDX-License-Identifier: GPL-3.0-or-later

use core::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachOError {
    TooSmall,
    BadMagic,
    Truncated,
    InvalidCommand,
    SegmentOverflow,
    SectionOverflow,
    NotARM64,
    UnsupportedFileType,
    InvalidOffset,
}

impl fmt::Display for MachOError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MachOError::TooSmall => write!(f, "buffer too small for Mach-O header"),
            MachOError::BadMagic => write!(f, "invalid Mach-O magic number"),
            MachOError::Truncated => write!(f, "Mach-O data is truncated"),
            MachOError::InvalidCommand => write!(f, "invalid load command"),
            MachOError::SegmentOverflow => write!(f, "segment extends beyond buffer"),
            MachOError::SectionOverflow => write!(f, "section extends beyond segment"),
            MachOError::NotARM64 => write!(f, "not an ARM64 Mach-O binary"),
            MachOError::UnsupportedFileType => write!(f, "unsupported Mach-O file type"),
            MachOError::InvalidOffset => write!(f, "invalid file offset"),
        }
    }
}

impl core::error::Error for MachOError {}

pub type Result<T> = core::result::Result<T, MachOError>;

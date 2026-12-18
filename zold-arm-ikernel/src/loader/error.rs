// SPDX-License-Identifier: GPL-3.0-or-later

use core::fmt;
use crate::memory::guest::GuestMemError;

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
    MemoryError(String),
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
            MachOError::MemoryError(e) => write!(f, "memory error: {}", e),
        }
    }
}

impl core::error::Error for MachOError {}

impl From<GuestMemError> for MachOError {
    fn from(e: GuestMemError) -> Self {
        MachOError::MemoryError(e.to_string())
    }
}

pub type Result<T> = core::result::Result<T, MachOError>;

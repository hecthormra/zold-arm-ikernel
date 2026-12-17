// SPDX-License-Identifier: GPL-3.0-or-later

mod error;
pub mod macho;
mod parser;

pub use error::{MachOError, Result};
pub use macho::*;
pub use parser::{parse_macho, is_macho, LoadedSegment, LoadedSection, ParsedMachO, MachOParser};

pub struct Loader;

impl Loader {
    pub fn new() -> Self {
        Self {}
    }

    pub fn is_macho(data: &[u8]) -> bool {
        parser::is_macho(data)
    }

    pub fn parse(data: &[u8]) -> Result<ParsedMachO> {
        parse_macho(data)
    }
}

impl Default for Loader {
    fn default() -> Self {
        Self::new()
    }
}

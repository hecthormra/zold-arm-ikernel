// SPDX-License-Identifier: GPL-3.0-or-later

use crate::loader::error::{MachOError, Result};
use crate::loader::macho::*;

#[derive(Debug)]
pub struct LoadedSegment {
    pub name: &'static str,
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub maxprot: u32,
    pub initprot: u32,
    pub sections: Vec<LoadedSection>,
}

#[derive(Debug)]
pub struct LoadedSection {
    pub name: &'static str,
    pub segname: &'static str,
    pub addr: u64,
    pub size: u64,
    pub offset: u64,
    pub align: u32,
    pub flags: u32,
}

#[derive(Debug)]
pub struct ParsedMachO {
    pub header: MachHeader64,
    pub segments: Vec<LoadedSegment>,
    pub entry_point: Option<u64>,
    pub dynamic_linker: Option<String>,
    pub install_name: Option<String>,
    pub dylibs: Vec<String>,
}

pub struct MachOParser<'a> {
    data: &'a [u8],
}

impl<'a> MachOParser<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    pub fn parse(self) -> Result<ParsedMachO> {
        if self.data.len() < MachHeader64::SIZE {
            return Err(MachOError::TooSmall);
        }

        let header: MachHeader64 = unsafe { self.data.get_unchecked(..MachHeader64::SIZE).as_ptr().cast::<MachHeader64>().read_unaligned() };

        if !MachHeader64::is_valid_magic(header.magic) {
            return Err(MachOError::BadMagic);
        }

        if !header.is_arm64() {
            return Err(MachOError::NotARM64);
        }

        let header_size = MachHeader64::SIZE;
        let cmd_start = header_size;
        let cmd_end = cmd_start.checked_add(header.sizeofcmds as usize).ok_or(MachOError::Truncated)?;
        if cmd_end > self.data.len() {
            return Err(MachOError::Truncated);
        }

        let mut segments = Vec::new();
        let mut entry_point: Option<u64> = None;
        let mut dynamic_linker: Option<String> = None;
        let mut install_name: Option<String> = None;
        let mut dylibs: Vec<String> = Vec::new();

        let mut offset = cmd_start;
        for _ in 0..header.ncmds {
            if offset + LoadCommand::SIZE > self.data.len() {
                return Err(MachOError::Truncated);
            }
            let cmd: LoadCommand = unsafe {
                self.data.get_unchecked(offset..offset + LoadCommand::SIZE).as_ptr().cast::<LoadCommand>().read_unaligned()
            };

            if cmd.cmdsize < LoadCommand::SIZE as u32 {
                return Err(MachOError::InvalidCommand);
            }
            let cmd_end = offset.checked_add(cmd.cmdsize as usize).ok_or(MachOError::Truncated)?;
            if cmd_end > self.data.len() {
                return Err(MachOError::Truncated);
            }

            match cmd.cmd {
                LC_SEGMENT_64 => {
                    let seg = self.parse_segment(offset, &cmd, &header)?;
                    segments.push(seg);
                }
                LC_MAIN => {
                    let ep: EntryPointCommand = unsafe {
                        self.data.get_unchecked(offset..offset + cmd.cmdsize as usize).as_ptr().cast::<EntryPointCommand>().read_unaligned()
                    };
                    entry_point = Some(ep.entryoff);
                }
                LC_LOAD_DYLINKER => {
                    let link: DylinkerCommand = unsafe {
                        self.data.get_unchecked(offset..offset + LoadCommand::SIZE).as_ptr().cast::<DylinkerCommand>().read_unaligned()
                    };
                    let name = self.read_cstring(offset + link.name as usize)?;
                    dynamic_linker = Some(name);
                }
                LC_ID_DYLIB => {
                    let lib: DylibCommand = unsafe {
                        self.data.get_unchecked(offset..offset + LoadCommand::SIZE).as_ptr().cast::<DylibCommand>().read_unaligned()
                    };
                    let name = self.read_cstring(offset + lib.name as usize)?;
                    install_name = Some(name);
                }
                LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_LAZY_LOAD_DYLIB | LC_LOAD_UPWARD_DYLIB | LC_REEXPORT_DYLIB => {
                    let lib: DylibCommand = unsafe {
                        self.data.get_unchecked(offset..offset + LoadCommand::SIZE).as_ptr().cast::<DylibCommand>().read_unaligned()
                    };
                    let name = self.read_cstring(offset + lib.name as usize)?;
                    dylibs.push(name);
                }
                _ => {}
            }

            offset = cmd_end;
        }

        Ok(ParsedMachO {
            header,
            segments,
            entry_point,
            dynamic_linker,
            install_name,
            dylibs,
        })
    }

    fn parse_segment(&self, cmd_offset: usize, _cmd: &LoadCommand, _header: &MachHeader64) -> Result<LoadedSegment> {
        let seg: SegmentCommand64 = unsafe {
            self.data.get_unchecked(cmd_offset..cmd_offset + SegmentCommand64::SIZE).as_ptr().cast::<SegmentCommand64>().read_unaligned()
        };

        if (seg.cmdsize as usize) < SegmentCommand64::SIZE {
            return Err(MachOError::SegmentOverflow);
        }

        let seg_name = seg.segname_str().unwrap_or("").to_string();
        let seg_name_static: &'static str = Box::leak(seg_name.into_boxed_str());

        let mut sections = Vec::new();
        let sect_start = cmd_offset + SegmentCommand64::SIZE;
        let sect_end = cmd_offset + seg.cmdsize as usize;
        if sect_end > self.data.len() {
            return Err(MachOError::SegmentOverflow);
        }

        let mut sect_offset = sect_start;
        for _ in 0..seg.nsects {
            if sect_offset + Section64::SIZE > sect_end {
                return Err(MachOError::SectionOverflow);
            }
            let sect: Section64 = unsafe {
                self.data.get_unchecked(sect_offset..sect_offset + Section64::SIZE).as_ptr().cast::<Section64>().read_unaligned()
            };

            let sect_name = sect.sectname_str().unwrap_or("").to_string();
            let seg_name_from_sect = sect.sectname_str().unwrap_or("").to_string();
            let sect_name_static: &'static str = Box::leak(sect_name.into_boxed_str());
            let seg_name_static2: &'static str = Box::leak(seg_name_from_sect.into_boxed_str());

            sections.push(LoadedSection {
                name: sect_name_static,
                segname: seg_name_static2,
                addr: sect.addr,
                size: sect.size,
                offset: sect.offset as u64,
                align: sect.align,
                flags: sect.flags,
            });

            sect_offset += Section64::SIZE;
        }

        Ok(LoadedSegment {
            name: seg_name_static,
            vmaddr: seg.vmaddr,
            vmsize: seg.vmsize,
            fileoff: seg.fileoff,
            filesize: seg.filesize,
            maxprot: seg.maxprot,
            initprot: seg.initprot,
            sections,
        })
    }

    fn read_cstring(&self, offset: usize) -> Result<String> {
        if offset >= self.data.len() {
            return Err(MachOError::InvalidOffset);
        }
        let mut end = offset;
        while end < self.data.len() && self.data[end] != 0 {
            end += 1;
        }
        if end >= self.data.len() {
            return Err(MachOError::Truncated);
        }
        core::str::from_utf8(&self.data[offset..end])
            .map(|s| s.to_string())
            .map_err(|_| MachOError::InvalidOffset)
    }
}

pub fn parse_macho(data: &[u8]) -> Result<ParsedMachO> {
    MachOParser::new(data).parse()
}

pub fn is_macho(data: &[u8]) -> bool {
    if data.len() < 4 {
        return false;
    }
    let magic = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    MachHeader64::is_valid_magic(magic)
}

// SPDX-License-Identifier: GPL-3.0-or-later

//! Testes de compatibilidade.
//! Valida comportamento do runtime contra especificações Darwin/POSIX.
//! Modelado após `tests/abi/` do iDroid (programas rodados tanto no XNU
//! quanto no ikernel cujos registros devem concordar).

use crate::loader::{
    is_macho, parse_macho, MachHeader64, MachOError, SegmentCommand64, LoadCommand,
    MH_MAGIC_64_LE, CPU_TYPE_ARM64, CPU_SUBTYPE_ARM64_ALL, FT_EXECUTE, LC_SEGMENT_64,
};
use crate::runtime::TrapDispatcher;

#[test]
fn trap_unknown_syscall_returns_enosys() {
    let disp = TrapDispatcher::new(false);
    let result = disp.dispatch(9999, [0; 6]);
    assert_eq!(result, -38i64 as u64);
}

#[test]
fn trap_noop_returns_zero() {
    let disp = TrapDispatcher::new(false);
    let result = disp.dispatch(0, [0; 6]);
    assert_eq!(result, 0);
}

#[test]
fn trap_seccomp_flag_stored() {
    let disp = TrapDispatcher::new(true);
    assert!(disp.is_seccomp_enabled());
    let disp2 = TrapDispatcher::new(false);
    assert!(!disp2.is_seccomp_enabled());
}

#[test]
fn macho_rejects_empty_buffer() {
    assert!(!is_macho(&[]));
    assert!(!is_macho(&[0u8; 3]));
}

#[test]
fn macho_rejects_bad_magic() {
    assert!(!is_macho(&[0u8; 4]));
    assert!(!is_macho(&[0xde, 0xad, 0xbe, 0xef]));
}

#[test]
fn macho_accepts_64le_magic() {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(&0xfeedfacfu32.to_le_bytes());
    assert!(is_macho(&buf));
}

#[test]
fn macho_accepts_64be_magic() {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(&0xcffaedfeu32.to_le_bytes());
    assert!(is_macho(&buf));
}

#[test]
fn macho_parse_truncated_header() {
    let err = parse_macho(&[0xfe, 0xed, 0xfa, 0xcf]).unwrap_err();
    assert_eq!(err, MachOError::TooSmall);
}

#[test]
fn macho_parse_bad_magic() {
    let buf = [0u8; 64];
    let err = parse_macho(&buf).unwrap_err();
    assert_eq!(err, MachOError::BadMagic);
}

#[test]
fn macho_parse_not_arm64() {
    let mut header_bytes = [0u8; 32];
    header_bytes[0..4].copy_from_slice(&0xfeedfacfu32.to_le_bytes());
    header_bytes[4..8].copy_from_slice(&0x01000007u32.to_le_bytes());
    header_bytes[8..12].copy_from_slice(&0u32.to_le_bytes());
    header_bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
    header_bytes[16..20].copy_from_slice(&0u32.to_le_bytes());
    header_bytes[20..24].copy_from_slice(&0u32.to_le_bytes());
    header_bytes[24..28].copy_from_slice(&0u32.to_le_bytes());
    header_bytes[28..32].copy_from_slice(&0u32.to_le_bytes());
    let err = parse_macho(&header_bytes).unwrap_err();
    assert_eq!(err, MachOError::NotARM64);
}

#[test]
fn macho_parse_valid_executable() {
    let mut buf = Vec::new();
    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_EXECUTE,
        ncmds: 0,
        sizeofcmds: 0,
        flags: 0,
        reserved: 0,
    };
    unsafe {
        buf.extend_from_slice(core::slice::from_raw_parts(
            &header as *const MachHeader64 as *const u8,
            MachHeader64::SIZE,
        ));
    }
    let parsed = parse_macho(&buf).unwrap();
    assert_eq!(parsed.segments.len(), 0);
    assert!(parsed.entry_point.is_none());
    assert!(parsed.dynamic_linker.is_none());
    assert!(parsed.dylibs.is_empty());
}

#[test]
fn macho_parse_segment_without_sections() {
    let mut buf = Vec::new();

    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_EXECUTE,
        ncmds: 1,
        sizeofcmds: SegmentCommand64::SIZE as u32,
        flags: 0,
        reserved: 0,
    };
    unsafe {
        buf.extend_from_slice(core::slice::from_raw_parts(
            &header as *const MachHeader64 as *const u8,
            MachHeader64::SIZE,
        ));
    }

    let cmd = LoadCommand {
        cmd: LC_SEGMENT_64,
        cmdsize: SegmentCommand64::SIZE as u32,
    };
    unsafe {
        buf.extend_from_slice(core::slice::from_raw_parts(
            &cmd as *const LoadCommand as *const u8,
            LoadCommand::SIZE,
        ));
    }

    let mut segname = [0u8; 16];
    segname[..b"__TEXT".len()].copy_from_slice(b"__TEXT");
    let seg = SegmentCommand64 {
        cmd: LC_SEGMENT_64,
        cmdsize: SegmentCommand64::SIZE as u32,
        segname,
        vmaddr: 0x1000,
        vmsize: 0x4000,
        fileoff: 0,
        filesize: 0x4000,
        maxprot: 7,
        initprot: 5,
        nsects: 0,
        flags: 0,
    };
    unsafe {
        buf.extend_from_slice(core::slice::from_raw_parts(
            &seg as *const SegmentCommand64 as *const u8,
            SegmentCommand64::SIZE,
        ));
    }

    let parsed = parse_macho(&buf).unwrap();
    assert_eq!(parsed.segments.len(), 1);
    assert_eq!(parsed.segments[0].name, "__TEXT");
    assert_eq!(parsed.segments[0].vmaddr, 0x1000);
    assert_eq!(parsed.segments[0].vmsize, 0x4000);
    assert_eq!(parsed.segments[0].sections.len(), 0);
}

#[test]
fn macho_parse_truncated_command() {
    let mut buf = Vec::new();

    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_EXECUTE,
        ncmds: 1,
        sizeofcmds: LoadCommand::SIZE as u32,
        flags: 0,
        reserved: 0,
    };
    unsafe {
        buf.extend_from_slice(core::slice::from_raw_parts(
            &header as *const MachHeader64 as *const u8,
            MachHeader64::SIZE,
        ));
    }

    let cmd = LoadCommand {
        cmd: LC_SEGMENT_64,
        cmdsize: 4,
    };
    unsafe {
        buf.extend_from_slice(core::slice::from_raw_parts(
            &cmd as *const LoadCommand as *const u8,
            LoadCommand::SIZE,
        ));
    }

    let err = parse_macho(&buf).unwrap_err();
    assert_eq!(err, MachOError::InvalidCommand);
}

#[test]
fn macho_parse_command_extends_beyond_buffer() {
    let mut buf = Vec::new();

    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_EXECUTE,
        ncmds: 1,
        sizeofcmds: LoadCommand::SIZE as u32,
        flags: 0,
        reserved: 0,
    };
    unsafe {
        buf.extend_from_slice(core::slice::from_raw_parts(
            &header as *const MachHeader64 as *const u8,
            MachHeader64::SIZE,
        ));
    }

    let cmd = LoadCommand {
        cmd: LC_SEGMENT_64,
        cmdsize: 1000,
    };
    unsafe {
        buf.extend_from_slice(core::slice::from_raw_parts(
            &cmd as *const LoadCommand as *const u8,
            LoadCommand::SIZE,
        ));
    }

    let err = parse_macho(&buf).unwrap_err();
    assert_eq!(err, MachOError::Truncated);
}

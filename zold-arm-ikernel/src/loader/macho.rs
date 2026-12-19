// SPDX-License-Identifier: GPL-3.0-or-later

pub const MH_MAGIC_64_LE: u32 = 0xfeedfacf;
pub const MH_MAGIC_64_BE: u32 = 0xcffaedfe;
pub const MH_MAGIC_LE: u32 = 0xfeedface;
pub const MH_MAGIC_BE: u32 = 0xcefaedfe;

pub const CPU_TYPE_ARM64: u32 = 0x0100000c;
pub const CPU_SUBTYPE_ARM64_ALL: u32 = 0;

pub const FT_EXECUTE: u32 = 2;
pub const FT_DYLIB: u32 = 6;
pub const FT_BUNDLE: u32 = 8;

pub const LC_SEGMENT_64: u32 = 0x19;
pub const LC_SYMTAB: u32 = 0x02;
pub const LC_DYSYMTAB: u32 = 0x0b;

// Máscaras/tipos de n_type (mach-o/nlist.h).
pub const N_EXT: u8 = 0x01;        // símbolo externo (visível fora do arquivo)
pub const N_TYPE_MASK: u8 = 0x0e;  // máscara do tipo de definição
pub const N_UNDF: u8 = 0x00;       // não definido
pub const N_ABS: u8 = 0x02;        // absoluto
pub const N_SECT: u8 = 0x0e;       // definido em uma seção
pub const N_INDR: u8 = 0x0a;       // indireto: alias para outro símbolo
pub const NO_SECT: u8 = 0;
pub const LC_LOAD_DYLINKER: u32 = 0x0e;
pub const LC_LOAD_DYLIB: u32 = 0x0c;
pub const LC_ID_DYLIB: u32 = 0x0d;
pub const LC_DYLD_CHAINED_FIXUPS: u32 = 0x80000034;
pub const LC_DYLD_EXPORTS_TRIE: u32 = 0x80000033;
pub const LC_LOAD_WEAK_DYLIB: u32 = 0x80000018;
pub const LC_LAZY_LOAD_DYLIB: u32 = 0x20000018;
pub const LC_LOAD_UPWARD_DYLIB: u32 = 0x80000020;
pub const LC_REEXPORT_DYLIB: u32 = 0x8000001f;
pub const LC_MAIN: u32 = 0x80000028;
pub const LC_DATA_IN_CODE: u32 = 0x1a;
pub const LC_FUNCTION_STARTS: u32 = 0x26;

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct MachHeader64 {
    pub magic: u32,
    pub cputype: u32,
    pub cpusubtype: u32,
    pub filetype: u32,
    pub ncmds: u32,
    pub sizeofcmds: u32,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct LoadCommand {
    pub cmd: u32,
    pub cmdsize: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct SegmentCommand64 {
    pub cmd: u32,
    pub cmdsize: u32,
    pub segname: [u8; 16],
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub maxprot: u32,
    pub initprot: u32,
    pub nsects: u32,
    pub flags: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct Section64 {
    pub sectname: [u8; 16],
    pub segname: [u8; 16],
    pub addr: u64,
    pub size: u64,
    pub offset: u32,
    pub align: u32,
    pub reloff: u32,
    pub nreloc: u32,
    pub flags: u32,
    pub reserved1: u32,
    pub reserved2: u32,
    pub reserved3: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct SymtabCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub symoff: u32,
    pub nsyms: u32,
    pub stroff: u32,
    pub strsize: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct Nlist64 {
    pub n_strx: u32,
    pub n_type: u8,
    pub n_sect: u8,
    pub n_desc: u16,
    pub n_value: u64,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct DysymtabCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub ilocalsym: u32,
    pub nlocalsym: u32,
    pub iextdefsym: u32,
    pub nextdefsym: u32,
    pub iundefsym: u32,
    pub nundefsym: u32,
    pub tocoff: u32,
    pub ntoc: u32,
    pub modtaboff: u32,
    pub nmodtab: u32,
    pub extrefsymoff: u32,
    pub nextrefsyms: u32,
    pub indirectsymoff: u32,
    pub nindirectsyms: u32,
    pub extreloff: u32,
    pub nextrel: u32,
    pub locreloff: u32,
    pub nlocrel: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct DylinkerCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub name: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct DylibCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub name: u32,
    pub timestamp: u32,
    pub current_version: u32,
    pub compatibility_version: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct EntryPointCommand {
    pub cmd: u32,
    pub cmdsize: u32,
    pub entryoff: u64,
    pub stacksize: u64,
}

impl MachHeader64 {
    pub const SIZE: usize = core::mem::size_of::<MachHeader64>();

    pub fn is_valid_magic(magic: u32) -> bool {
        matches!(
            magic,
            MH_MAGIC_64_LE | MH_MAGIC_64_BE | MH_MAGIC_LE | MH_MAGIC_BE
        )
    }

    pub fn is_arm64(&self) -> bool {
        self.cputype == CPU_TYPE_ARM64
    }

    pub fn is_executable(&self) -> bool {
        self.filetype == FT_EXECUTE
    }

    /// Entry point padrão (antigo, para executáveis sem LC_MAIN).
    /// Em binários modernos, LC_MAIN é usado.
    pub fn entry_point(&self) -> u64 {
        0 // Placeholder; LC_MAIN deve ser usado
    }
}

impl LoadCommand {
    pub const SIZE: usize = core::mem::size_of::<LoadCommand>();
}

impl SegmentCommand64 {
    pub const SIZE: usize = core::mem::size_of::<SegmentCommand64>();

    pub fn segname_str(&self) -> Option<&str> {
        core::str::from_utf8(&self.segname).ok().map(|s| s.trim_end_matches('\0'))
    }
}

impl Section64 {
    pub const SIZE: usize = core::mem::size_of::<Section64>();

    pub fn sectname_str(&self) -> Option<&str> {
        core::str::from_utf8(&self.sectname).ok().map(|s| s.trim_end_matches('\0'))
    }
}

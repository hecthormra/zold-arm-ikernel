// SPDX-License-Identifier: GPL-3.0-or-later
//! Gera um Mach-O stub mínimo para uma dylib faltante do dyld_shared_cache.
//! O stub exporta símbolos vazios (endereço 0) apenas para permitir que o
//! loader continue o carregamento do bundle sem falhar na leitura da dylib.

use std::env;
use std::fs;
use std::path::Path;

const MH_MAGIC_64_LE: u32 = 0xfeedfacf;
const CPU_TYPE_ARM64: u32 = 0x100000c;
const CPU_SUBTYPE_ARM64_ALL: u32 = 0;
const FT_DYLIB: u32 = 6;
const LC_SEGMENT_64: u32 = 0x19;
const LC_ID_DYLIB: u32 = 0x2d;
const LC_SYMTAB: u32 = 0x02;
const N_SECT: u8 = 0x0e;
const N_EXT: u8 = 0x01;
const N_TYPE_MASK: u8 = 0x1e;

#[repr(C, packed)]
struct MachHeader64 {
    magic: u32,
    cputype: u32,
    cpusubtype: u32,
    filetype: u32,
    ncmds: u32,
    sizeofcmds: u32,
    flags: u32,
    reserved: u32,
}

#[repr(C, packed)]
struct SegmentCommand64 {
    cmd: u32,
    cmdsize: u32,
    segname: [u8; 16],
    vmaddr: u64,
    vmsize: u64,
    fileoff: u64,
    filesize: u64,
    maxprot: u32,
    initprot: u32,
    nsects: u32,
    flags: u32,
}

#[repr(C, packed)]
struct EntryPointCommand {
    cmd: u32,
    cmdsize: u32,
    entryoff: u64,
    stacksize: u64,
}

#[repr(C, packed)]
struct DylibCommand {
    cmd: u32,
    cmdsize: u32,
    name_offset: u32,
    timestamp: u32,
    current_version: u32,
    compatibility_version: u32,
}

#[repr(C, packed)]
struct SymtabCommand {
    cmd: u32,
    cmdsize: u32,
    symoff: u32,
    nsyms: u32,
    stroff: u32,
    strsize: u32,
}

#[repr(C, packed)]
struct Nlist64 {
    n_strx: u32,
    n_type: u8,
    n_sect: u8,
    n_desc: u16,
    n_value: u64,
}

fn build_stub(install_name: &str, symbols: &[&str]) -> Vec<u8> {
    let mut buf = Vec::new();

    // Cabeçalho
    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_DYLIB,
        ncmds: 4,
        sizeofcmds: 0, // preenchido depois
        flags: 0,
        reserved: 0,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(&header as *const MachHeader64 as *const u8, std::mem::size_of::<MachHeader64>())
    });

    // Segmento __TEXT mínimo
    let mut segname = [0u8; 16];
    segname[..b"__TEXT".len()].copy_from_slice(b"__TEXT");
    let seg = SegmentCommand64 {
        cmd: LC_SEGMENT_64,
        cmdsize: std::mem::size_of::<SegmentCommand64>() as u32,
        segname,
        vmaddr: 0x100000000,
        vmsize: 0x1000,
        fileoff: 0,
        filesize: 0,
        maxprot: 7,
        initprot: 5,
        nsects: 0,
        flags: 0,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(&seg as *const SegmentCommand64 as *const u8, std::mem::size_of::<SegmentCommand64>())
    });

    // LC_ID_DYLIB
    let name_bytes = install_name.as_bytes();
    let name_padded_len = (name_bytes.len() + 1 + 7) & !7; // alinhar a 8 bytes
    let dylib = DylibCommand {
        cmd: LC_ID_DYLIB,
        cmdsize: (std::mem::size_of::<DylibCommand>() - 4 + name_padded_len) as u32,
        name_offset: std::mem::size_of::<DylibCommand>() as u32 - 4,
        timestamp: 0,
        current_version: 1,
        compatibility_version: 1,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(&dylib as *const DylibCommand as *const u8, std::mem::size_of::<DylibCommand>() - 4)
    });
    buf.extend_from_slice(name_bytes);
    buf.push(0);
    while buf.len() % 8 != 0 {
        buf.push(0);
    }

    // LC_SYMTAB com símbolos vazios
    let strtab_start = buf.len();
    let mut strtab = Vec::new();
    strtab.push(0); // string vazia no offset 0
    for sym in symbols {
        strtab.extend_from_slice(sym.as_bytes());
        strtab.push(0);
    }

    let symoff = buf.len() as u32;
    let nsyms = symbols.len() as u32;
    // 3 símbolos: um local (ignorado), um definido, um N_EXT
    let total_nsyms = 3u32;
    let symtab_size = (std::mem::size_of::<Nlist64>() * 3) as u32;
    let stroff = (symoff + symtab_size) as u32;
    let strsize = strtab.len() as u32;

    // Símbolo 0: local, não definido (ignorado pelo loader)
    buf.extend_from_slice(&Nlist64 {
        n_strx: 0,
        n_type: 0,
        n_sect: 0,
        n_desc: 0,
        n_value: 0,
    }.to_le_bytes_unsafe());

    // Símbolo 1: definido (N_SECT|N_EXT) com valor 0
    let name1 = symbols.first().copied().unwrap_or("");
    let name1_offset = strtab.iter().position(|&b| b == 0).unwrap_or(0) + 1; // após o NUL inicial
    buf.extend_from_slice(&Nlist64 {
        n_strx: name1_offset as u32,
        n_type: N_SECT | N_EXT,
        n_sect: 1,
        n_desc: 0,
        n_value: 0,
    }.to_le_bytes_unsafe());

    // Símbolo 2: N_EXT definido com valor 0
    buf.extend_from_slice(&Nlist64 {
        n_strx: 0,
        n_type: N_EXT,
        n_sect: 0,
        n_desc: 0,
        n_value: 0,
    }.to_le_bytes_unsafe());

    buf.extend_from_slice(&strtab);

    let symtab = SymtabCommand {
        cmd: LC_SYMTAB,
        cmdsize: std::mem::size_of::<SymtabCommand>() as u32,
        symoff,
        nsyms: total_nsyms,
        stroff,
        strsize,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(&symtab as *const SymtabCommand as *const u8, std::mem::size_of::<SymtabCommand>())
    });

    // Atualizar sizeofcmds
    let sizeofcmds = (buf.len() - std::mem::size_of::<MachHeader64>()) as u32;
    buf[16..20].copy_from_slice(&sizeofcmds.to_le_bytes());

    buf
}

trait ToLeBytes {
    fn to_le_bytes_unsafe(&self) -> Vec<u8>;
}

impl ToLeBytes for Nlist64 {
    fn to_le_bytes_unsafe(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&self.n_strx.to_le_bytes());
        b.push(self.n_type);
        b.push(self.n_sect);
        b.extend_from_slice(&self.n_desc.to_le_bytes());
        b.extend_from_slice(&self.n_value.to_le_bytes());
        b
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("Uso: gen_dylib_stub <install_name> [symbol1] [symbol2] ...");
        std::process::exit(1);
    }

    let install_name = &args[0];
    let symbols: Vec<&str> = args[1..].iter().map(|s| s.as_str()).collect();

    let stub = build_stub(install_name, &symbols);

    let out_path = format!("real_ios_bundle/{}", install_name.trim_start_matches('/'));
    fs::create_dir_all(Path::new(&out_path).parent().unwrap()).unwrap();
    fs::write(&out_path, &stub).unwrap();

    println!("Stub gerado: {} ({} bytes, {} símbolos)", out_path, stub.len(), symbols.len());
}

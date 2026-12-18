// SPDX-License-Identifier: GPL-3.0-or-later
//
// Gera mem_guest.bin (Mach-O ARM64) a partir de mem_guest.s.
//
// Uso:
//   cargo run --example gen_mem_macho [-- saida.bin]
//
// Requer `aarch64-linux-gnu-as` e `aarch64-linux-gnu-objcopy` (binutils cross)
// no PATH. O guest é montado, extraído de .text e embrulhado em um Mach-O
// estático com um único segmento __TEXT em 0x10001000 (RWX, para o guest
// escrever seu buffer via syscalls).

use std::fs;
use std::mem::size_of;
use std::process::Command;

fn main() {
    let asm = include_str!("mem_guest.s");
    let out_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "mem_guest.bin".to_string());

    let dir = std::env::temp_dir().join("zold_mem_guest");
    fs::create_dir_all(&dir).unwrap();
    let s = dir.join("mem_guest.s");
    let o = dir.join("mem_guest.o");
    let text = dir.join("mem_text.bin");
    fs::write(&s, asm).unwrap();

    let st = Command::new("aarch64-linux-gnu-as")
        .arg(&s)
        .arg("-o")
        .arg(&o)
        .status()
        .expect("falha ao rodar aarch64-linux-gnu-as (instale binutils-cross)");
    assert!(st.success(), "as falhou");

    let st = Command::new("aarch64-linux-gnu-objcopy")
        .arg("-O")
        .arg("binary")
        .arg("--only-section=.text")
        .arg(&o)
        .arg(&text)
        .status()
        .expect("falha ao rodar aarch64-linux-gnu-objcopy");
    assert!(st.success(), "objcopy falhou");

    let blob = fs::read(&text).unwrap();
    assert!(!blob.is_empty(), "blob vazio");

    use zold_arm_ikernel::loader::macho::*;

    let mut buf = Vec::new();

    // Segmento __TEXT em 0x10001000 (abaixo do stack em 0x1fff00000).
    const SEG_VADDR: u64 = 0x100001000; // 4GB + 0x1000 (abaixo do stack)
    const SEG_VMSIZE: u64 = 0x1000; // o blob cabe em uma página

    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_EXECUTE,
        ncmds: 2,
        sizeofcmds: (size_of::<LoadCommand>() + size_of::<SegmentCommand64>()
            + size_of::<LoadCommand>()
            + size_of::<EntryPointCommand>()) as u32,
        flags: 0,
        reserved: 0,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            &header as *const MachHeader64 as *const u8,
            size_of::<MachHeader64>(),
        )
    });

    // O parser lê um LoadCommand (8 bytes) e depois o SegmentCommand64
    // completo (com cmd/cmdsize) em offset+8; cmdsize externo = 8 + 72.
    let seg_load_cmd = LoadCommand {
        cmd: LC_SEGMENT_64,
        cmdsize: (size_of::<LoadCommand>() + size_of::<SegmentCommand64>()) as u32,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            &seg_load_cmd as *const LoadCommand as *const u8,
            size_of::<LoadCommand>(),
        )
    });

    let header_and_loadcmds_size = size_of::<MachHeader64>()
        + (size_of::<LoadCommand>() + size_of::<SegmentCommand64>())
        + (size_of::<LoadCommand>() + size_of::<EntryPointCommand>());

    let mut segname = [0u8; 16];
    segname[..b"__TEXT".len()].copy_from_slice(b"__TEXT");
    let seg = SegmentCommand64 {
        cmd: LC_SEGMENT_64,
        cmdsize: size_of::<SegmentCommand64>() as u32,
        segname,
        vmaddr: SEG_VADDR,
        vmsize: SEG_VMSIZE,
        fileoff: header_and_loadcmds_size as u64,
        filesize: blob.len() as u64,
        maxprot: 7, // RWX
        initprot: 7, // RWX (o guest escreve no buffer)
        nsects: 0,
        flags: 0,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            &seg as *const SegmentCommand64 as *const u8,
            size_of::<SegmentCommand64>(),
        )
    });

    let main_load_cmd = LoadCommand {
        cmd: LC_MAIN,
        cmdsize: (size_of::<LoadCommand>() + size_of::<EntryPointCommand>()) as u32,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            &main_load_cmd as *const LoadCommand as *const u8,
            size_of::<LoadCommand>(),
        )
    });

    let main_cmd = EntryPointCommand {
        cmd: LC_MAIN,
        cmdsize: size_of::<EntryPointCommand>() as u32,
        entryoff: 0, // entry = SEG_VADDR
        stacksize: 0,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            &main_cmd as *const EntryPointCommand as *const u8,
            size_of::<EntryPointCommand>(),
        )
    });

    while buf.len() % 16 != 0 {
        buf.push(0);
    }
    buf.extend_from_slice(&blob);
    while buf.len() % 16 != 0 {
        buf.push(0);
    }

    fs::write(&out_path, &buf).unwrap();
    println!(
        "{} (Mach-O) gerado: {} bytes (texto: {})",
        out_path,
        buf.len(),
        blob.len()
    );
}
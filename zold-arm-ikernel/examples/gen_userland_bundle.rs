// SPDX-License-Identifier: GPL-3.0-or-later
//
// Gera um bundle de userland iOS sintético (sem binários da Apple) para
// validar o mini-dyld em qemu-aarch64:
//
//   cargo run --example gen_userland_bundle -- <diretorio_saida>
//
// O bundle produzido:
//   <dir>/usr/lib/libSystem.B.dylib   — dylib stub que exporta _memcpy
//                                       (código real) e um alias N_INDR
//                                       _strcpy -> _memcpy.
//   <dir>/bin/ps                      — executável que importa _memcpy e
//                                       _strcpy via LC_DYLD_CHAINED_FIXUPS,
//                                       chama memcpy e faz write(1) + exit(0).
//
// Execução (qemu-aarch64 em host x86_64, ou nativo aarch64):
//   cargo build --target aarch64-unknown-linux-gnu
//   qemu-aarch64 ./target/aarch64-unknown-linux-gnu/debug/zold-arm-ikernel \
//       --bundle <dir> --main bin/ps
//
// Saída esperada: `hello\n` e código de saída 0.
//
// Este bundle é SINTÉTICO: não contém binários da Apple. O userland iOS 16
// real (/bin/ps do dyld_shared_cache) requer extrair o cache de um device
// real, que não é redistribuível e fica fora do escopo deste protótipo.

use std::fs;
use std::path::Path;
use std::process::Command;

use zold_arm_ikernel::loader::macho::{
    CPU_TYPE_ARM64, EntryPointCommand, FT_DYLIB, FT_EXECUTE, LC_DYLD_CHAINED_FIXUPS, LC_ID_DYLIB,
    LC_LOAD_DYLIB, LC_MAIN, LC_SEGMENT_64, LC_SYMTAB, MachHeader64, N_EXT, N_INDR, N_SECT,
    SegmentCommand64,
};

const MH_MAGIC: u32 = zold_arm_ikernel::loader::macho::MH_MAGIC_64_LE;

/// vmaddr(__TEXT) do executável principal (bin/ps), dentro do espaço do guest
/// (0x1_0000_0000..0x3_0000_0000).
const MAIN_TEXT: u64 = 0x1_0000_1000;
/// vmaddr(__TEXT) do libSystem stub (zona de "cache" do dyld).
const LIBSYSTEM_TEXT: u64 = 0x1_8000_0000;
const PAGE: u64 = 0x1000;

const LIB_INSTALL_NAME: &str = "/usr/lib/libSystem.B.dylib";

fn le16(v: u16) -> [u8; 2] { v.to_le_bytes() }
fn le32(v: u32) -> [u8; 4] { v.to_le_bytes() }
fn le64(v: u64) -> [u8; 8] { v.to_le_bytes() }

fn run(cmd: &mut Command) {
    let st = cmd.status().unwrap_or_else(|e| panic!("falha ao executar {:?}: {e}", cmd.get_program()));
    assert!(st.success(), "comando falhou: {:?}", cmd.get_program());
}

/// Monta um arquivo assembly e retorna o conteúdo da seção .text.
fn assemble_text(asm: &str, obj: &Path, text: &Path) {
    let asm_path = obj.with_extension("s");
    fs::write(&asm_path, asm).unwrap();
    run(Command::new("aarch64-linux-gnu-as").arg(&asm_path).arg("-o").arg(obj));
    run(Command::new("aarch64-linux-gnu-objcopy")
        .arg("-O").arg("binary").arg("--only-section=.text").arg(obj).arg(text));
}

/// Lê o offset de um símbolo (valor em um .o relocável) via nm.
fn symbol_offset(obj: &Path, name: &str) -> u64 {
    let out = Command::new("aarch64-linux-gnu-nm").arg(obj).output().unwrap();
    let txt = String::from_utf8_lossy(&out.stdout);
    for line in txt.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() == 3 && parts[2] == name {
            return u64::from_str_radix(parts[0], 16).unwrap();
        }
    }
    panic!("símbolo {name} não encontrado em {obj:?}");
}

fn header(ncmds: u32, sizeofcmds: u32, filetype: u32) -> Vec<u8> {
    let h = MachHeader64 {
        magic: MH_MAGIC,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: 0,
        filetype,
        ncmds,
        sizeofcmds,
        flags: 0,
        reserved: 0,
    };
    unsafe {
        std::slice::from_raw_parts(&h as *const MachHeader64 as *const u8, MachHeader64::SIZE).to_vec()
    }
}

fn segment_cmd(name: &str, vmaddr: u64, vmsize: u64, fileoff: u64, filesize: u64, initprot: u32) -> Vec<u8> {
    let mut segname = [0u8; 16];
    segname[..name.len()].copy_from_slice(name.as_bytes());
    let s = SegmentCommand64 {
        cmd: LC_SEGMENT_64,
        cmdsize: SegmentCommand64::SIZE as u32,
        segname,
        vmaddr,
        vmsize,
        fileoff,
        filesize,
        maxprot: initprot,
        initprot,
        nsects: 0,
        flags: 0,
    };
    unsafe {
        std::slice::from_raw_parts(&s as *const SegmentCommand64 as *const u8, SegmentCommand64::SIZE).to_vec()
    }
}

fn dylib_cmd(cmd: u32, name: &str) -> Vec<u8> {
    let name_bytes = name.as_bytes();
    let mut cmdsize = 24usize + name_bytes.len() + 1;
    cmdsize = (cmdsize + 7) & !7;
    let mut buf = Vec::new();
    buf.extend_from_slice(&le32(cmd));
    buf.extend_from_slice(&le32(cmdsize as u32));
    buf.extend_from_slice(&le32(24));        // name offset (após o cabeçalho do comando)
    buf.extend_from_slice(&le32(0));         // timestamp
    buf.extend_from_slice(&le32(0));         // current_version
    buf.extend_from_slice(&le32(0));         // compatibility_version
    buf.extend_from_slice(name_bytes);
    buf.push(0);
    while buf.len() % 8 != 0 {
        buf.push(0);
    }
    assert_eq!(buf.len(), cmdsize);
    buf
}

fn chained_fixups_cmd(dataoff: u32, datasize: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&le32(LC_DYLD_CHAINED_FIXUPS));
    buf.extend_from_slice(&le32(16));
    buf.extend_from_slice(&le32(dataoff));
    buf.extend_from_slice(&le32(datasize));
    buf
}

/// BIND entry (DYLD_CHAINED_PTR_64_OFFSET):
/// bit63=bind(1), bits51-62=next (unidades de 4 bytes), bits24-31=addend, bits0-23=ordinal.
fn bind_entry(ordinal: u32, addend: u64, next: u64) -> u64 {
    (1u64 << 63) | (next << 51) | (addend << 24) | (ordinal as u64 & 0xffffff)
}

fn pad16(buf: &mut Vec<u8>) {
    while buf.len() % 16 != 0 {
        buf.push(0);
    }
}

/// Uma entrada nlist_64 (16 bytes, packed).
fn nlist(strx: u32, n_type: u8, n_sect: u8, n_desc: u16, n_value: u64) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&strx.to_le_bytes());
    b[4] = n_type;
    b[5] = n_sect;
    b[6..8].copy_from_slice(&n_desc.to_le_bytes());
    b[8..16].copy_from_slice(&n_value.to_le_bytes());
    b
}

fn symtab_cmd_bytes(symoff: u32, nsyms: u32, stroff: u32, strsize: u32) -> Vec<u8> {
    // LC_SYMTAB padrão: cmd, cmdsize, symoff, nsyms, stroff, strsize (24 bytes).
    let mut b = Vec::new();
    b.extend_from_slice(&le32(LC_SYMTAB));
    b.extend_from_slice(&le32(24));
    b.extend_from_slice(&le32(symoff));
    b.extend_from_slice(&le32(nsyms));
    b.extend_from_slice(&le32(stroff));
    b.extend_from_slice(&le32(strsize));
    assert_eq!(b.len(), 24);
    b
}

fn main() {
    let out_dir = std::env::args().nth(1).expect("uso: gen_userland_bundle <diretorio>");
    let out = Path::new(&out_dir);
    fs::create_dir_all(out.join("usr/lib")).unwrap();
    fs::create_dir_all(out.join("bin")).unwrap();
    let tmp = std::env::temp_dir().join("zold_userland_bundle");
    fs::create_dir_all(&tmp).unwrap();

    // =====================================================================
    // libSystem.B.dylib: _memcpy (código real) + alias N_INDR _strcpy -> _memcpy
    // =====================================================================
    let lib_asm = r#"
        .text
        .align 2
        .globl _memcpy
_memcpy:
        cbz     x2, 2f
1:
        ldrb    w3, [x1], #1
        strb    w3, [x0], #1
        subs    x2, x2, #1
        b.ne    1b
2:
        ret
"#;
    let lib_obj = tmp.join("libsystem.o");
    let lib_text = tmp.join("libsystem.text.bin");
    assemble_text(lib_asm, &lib_obj, &lib_text);
    let memcpy_off = symbol_offset(&lib_obj, "_memcpy");
    assert_eq!(memcpy_off, 0, "_memcpy deve estar no offset 0 do .text");
    let lib_code = fs::read(&lib_text).unwrap();

    // layout do arquivo: header(32) | comandos | pad16 | .text | symtab | strtab
    let id_dylib = dylib_cmd(LC_ID_DYLIB, LIB_INSTALL_NAME);
    // String table começa com NUL (offset 0 = ""): "_memcpy" em 1, "_strcpy" em 9.
    let strtab = b"\0_memcpy\0_strcpy\0";
    let nsyms: u32 = 3;
    let strsize = strtab.len() as u32;
    let st_cmdsize = 24usize;
    let seg_lib = segment_cmd("__TEXT", LIBSYSTEM_TEXT, PAGE, 0, lib_code.len() as u64, 5);
    let sizeofcmds_lib = (seg_lib.len() + id_dylib.len() + st_cmdsize) as u32;
    let text_off_lib = ((32 + sizeofcmds_lib as u64) + 15) & !15;
    // Reconstrói segmento com o fileoff correto (o tamanho do comando não muda).
    let seg_lib = segment_cmd("__TEXT", LIBSYSTEM_TEXT, PAGE, text_off_lib, lib_code.len() as u64, 5);
    let sizeofcmds_lib = (seg_lib.len() + id_dylib.len() + st_cmdsize) as u32;
    let text_off_lib = ((32 + sizeofcmds_lib as u64) + 15) & !15;
    let symtab_off_lib = text_off_lib + lib_code.len() as u64;
    let stroff_lib = symtab_off_lib + (nsyms as u64 * 16);

    let mut lib_buf = header(3, sizeofcmds_lib, FT_DYLIB);
    lib_buf.extend_from_slice(&seg_lib);
    lib_buf.extend_from_slice(&id_dylib);
    let st = symtab_cmd_bytes(symtab_off_lib as u32, nsyms, stroff_lib as u32, strsize);
    lib_buf.extend_from_slice(&st);
    pad16(&mut lib_buf);
    assert_eq!(lib_buf.len(), text_off_lib as usize);
    lib_buf.extend_from_slice(&lib_code);

    // Símbolos: idx0 local; idx1 _memcpy definido (N_SECT|N_EXT) em
    // LIBSYSTEM_TEXT; idx2 _strcpy indireto (N_INDR|N_EXT) cujo n_value é o
    // offset na string table do nome alvo ("_memcpy" = 1).
    let syms = [
        nlist(0, 0, 0, 0, 0),
        nlist(1, N_SECT | N_EXT, 1, 0, LIBSYSTEM_TEXT),
        nlist(9, N_INDR | N_EXT, 0, 0, 1),
    ];
    for s in &syms {
        lib_buf.extend_from_slice(s);
    }
    lib_buf.extend_from_slice(strtab);
    fs::write(out.join("usr/lib/libSystem.B.dylib"), &lib_buf).unwrap();
    println!(
        "libSystem.B.dylib: {} bytes (_memcpy @ 0x{:x}, _strcpy N_INDR -> _memcpy)",
        lib_buf.len(), LIBSYSTEM_TEXT
    );

    // =====================================================================
    // bin/ps: importa _memcpy e _strcpy via LC_DYLD_CHAINED_FIXUPS
    // =====================================================================
    let ps_asm = r#"
        .text
        .align 2
        .globl _main
_main:
        adr     x0, got_memcpy
        ldr     x9, [x0]              // x9 = endereço resolvido de _memcpy
        adr     x0, dest_buf
        adr     x1, src_msg
        mov     x2, #8                // _memcpy(dest_buf, src_msg, 8)
        blr     x9
        mov     x0, #1                // write(1, dest_buf, 7)
        adr     x1, dest_buf
        mov     x2, #7
        mov     x16, #4               // SYS_WRITE
        brk     #0x80
        mov     x0, #0                // exit(0)
        mov     x16, #1               // SYS_EXIT
        brk     #0x80
got_memcpy:   .fill 8, 1, 0           // BIND _memcpy (ordinal 0)
got_strcpy:   .fill 8, 1, 0           // BIND _strcpy (ordinal 1, alias N_INDR)
dest_buf:     .fill 64, 1, 0
src_msg:      .asciz "hello\n"
"#;
    let ps_obj = tmp.join("ps.o");
    let ps_text = tmp.join("ps.text.bin");
    assemble_text(ps_asm, &ps_obj, &ps_text);
    let got_memcpy_off = symbol_offset(&ps_obj, "got_memcpy");
    let got_strcpy_off = symbol_offset(&ps_obj, "got_strcpy");
    assert!(got_memcpy_off < got_strcpy_off);
    assert_eq!(got_strcpy_off - got_memcpy_off, 8);
    let next = (got_strcpy_off - got_memcpy_off) / 4; // unidades de 4 bytes
    let mut ps_code = fs::read(&ps_text).unwrap();

    // Escreve BIND encodings nos slots GOT (sobrepõe o .fill inicial).
    let bind_memcpy = bind_entry(0, 0, next);   // _memcpy, encadeia para got_strcpy
    let bind_strcpy = bind_entry(1, 0, 0);      // _strcpy, fim da cadeia
    ps_code[got_memcpy_off as usize..got_memcpy_off as usize + 8].copy_from_slice(&bind_memcpy.to_le_bytes());
    ps_code[got_strcpy_off as usize..got_strcpy_off as usize + 8].copy_from_slice(&bind_strcpy.to_le_bytes());

    let load_dylib = dylib_cmd(LC_LOAD_DYLIB, LIB_INSTALL_NAME);
    let main_entry = EntryPointCommand {
        cmd: LC_MAIN,
        cmdsize: std::mem::size_of::<EntryPointCommand>() as u32,
        entryoff: 0, // _main está no offset 0 do __TEXT
        stacksize: 0,
    };
    let main_cmd = unsafe {
        std::slice::from_raw_parts(
            &main_entry as *const EntryPointCommand as *const u8,
            std::mem::size_of::<EntryPointCommand>(),
        )
        .to_vec()
    };
    assert_eq!(main_cmd.len(), 24);

    // Blob dos chained fixups. Layout relativo ao início do blob (dataoff):
    //   0..28   header dyld_chained_fixups_header
    //   28..32  starts_offset (seg_count)
    //   32..36  seg_info_offset[0] = 8 (relativo a starts_offset)
    //   36..60  dyld_chained_starts_in_segment + page_start[0]
    //   60..68  imports (2 x dyld_chained_import)
    //   68..    nomes importados
    let starts_off = 28u32;
    let starts_base = starts_off as usize;
    let seg_count_off = starts_base;
    let seg_info_off = starts_base + 4;
    let seg_info_rel = 8u32;
    let starts_in_seg_off = starts_base + seg_info_rel as usize;
    let page_starts_off = starts_in_seg_off + 22;
    let imports_off = page_starts_off + 2;
    let symbols_off = imports_off + 2 * 4;
    let names = b"_memcpy\0_strcpy\0";
    let fixups_len = symbols_off + names.len();
    let mut fixups = vec![0u8; fixups_len];

    fixups[0..4].copy_from_slice(&le32(0)); // version
    fixups[4..8].copy_from_slice(&le32(starts_off)); // starts_off
    fixups[8..12].copy_from_slice(&le32(imports_off as u32)); // imports_off
    fixups[12..16].copy_from_slice(&le32(symbols_off as u32)); // symbols_off
    fixups[16..20].copy_from_slice(&le32(2)); // imports_count
    fixups[20..24].copy_from_slice(&le32(1)); // imports_format (DYLD_CHAINED_IMPORT)
    fixups[24..28].copy_from_slice(&le32(0)); // symbols_format

    fixups[seg_count_off..seg_count_off + 4].copy_from_slice(&le32(1)); // seg_count
    fixups[seg_info_off..seg_info_off + 4].copy_from_slice(&le32(seg_info_rel));

    // starts_in_segment: size u32, page_size u16, pointer_format u16,
    // segment_offset u64, max_valid_pointer u32, page_count u16, page_start[]
    let mut sis = Vec::new();
    sis.extend_from_slice(&le32(0)); // size
    sis.extend_from_slice(&le16(PAGE as u16)); // page_size
    sis.extend_from_slice(&le16(6)); // pointer_format = DYLD_CHAINED_PTR_64_OFFSET
    sis.extend_from_slice(&le64(0)); // segment_offset = vmaddr - base = 0
    sis.extend_from_slice(&le32(0)); // max_valid_pointer
    sis.extend_from_slice(&le16(1)); // page_count
    sis.extend_from_slice(&le16(got_memcpy_off as u16)); // page_start
    assert_eq!(sis.len(), 24);
    fixups[starts_in_seg_off..starts_in_seg_off + 24].copy_from_slice(&sis);

    let import_memcpy = 1u32 | (0u32 << 8) | (0u32 << 9); // libSystem, _memcpy
    let import_strcpy = 1u32 | (0u32 << 8) | (8u32 << 9); // libSystem, _strcpy (nome em +8)
    fixups[imports_off..imports_off + 4].copy_from_slice(&le32(import_memcpy));
    fixups[imports_off + 4..imports_off + 8].copy_from_slice(&le32(import_strcpy));
    fixups[symbols_off..symbols_off + names.len()].copy_from_slice(names);

    let sizeofcmds_ps = (SegmentCommand64::SIZE + load_dylib.len() + main_cmd.len() + 16) as u32;
    // fileoff do segmento aponta para onde o .text fica no arquivo (após comandos + pad16).
    let text_off_ps = ((32 + sizeofcmds_ps as u64) + 15) & !15;
    let seg_ps = segment_cmd("__TEXT", MAIN_TEXT, PAGE, text_off_ps, ps_code.len() as u64, 7);
    let fixups_file_off = text_off_ps + ps_code.len() as u64;
    let chained_cmd = chained_fixups_cmd(fixups_file_off as u32, fixups_len as u32);
    let mut ps_buf = header(4, sizeofcmds_ps, FT_EXECUTE);
    ps_buf.extend_from_slice(&seg_ps);
    ps_buf.extend_from_slice(&load_dylib);
    ps_buf.extend_from_slice(&main_cmd);
    ps_buf.extend_from_slice(&chained_cmd);
    pad16(&mut ps_buf);
    assert_eq!(ps_buf.len(), text_off_ps as usize);
    ps_buf.extend_from_slice(&ps_code);
    assert_eq!(ps_buf.len(), fixups_file_off as usize);
    ps_buf.extend_from_slice(&fixups);

    fs::write(out.join("bin/ps"), &ps_buf).unwrap();
    println!(
        "bin/ps: {} bytes (entry 0x{:x}, got_memcpy@+0x{:x}, got_strcpy@+0x{:x})",
        ps_buf.len(), MAIN_TEXT, got_memcpy_off, got_strcpy_off
    );
    println!("Bundle em: {}", out.display());
    println!("\nExecutar em qemu-aarch64:");
    println!(
        "  qemu-aarch64 ./target/aarch64-unknown-linux-gnu/debug/zold-arm-ikernel --bundle {} --main bin/ps",
        out.display()
    );
    println!("Saída esperada: hello\\n  exit 0");
}

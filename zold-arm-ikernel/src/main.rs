// SPDX-License-Identifier: GPL-3.0-or-later

//! zold-arm-ikernel — Binary de teste e demonstração.
//! 
//! Este binário demonstra o carregamento e execução de código guest ARM64.

use zold_arm_ikernel::runtime::Runtime;
use zold_arm_ikernel::loader::Loader;
use zold_arm_ikernel::memory::guest::create_default_guest_memory;
use std::sync::Arc;

/// Cria um binário Mach-O ARM64 mínimo para teste (header + LC_SEGMENT_64 + LC_MAIN).
/// O código guest faz: write(1, "hello from guest\n", 18); exit(0)
/// Layout do arquivo: header + load commands + segment data (guest_code)
fn create_test_macho() -> Vec<u8> {
    use zold_arm_ikernel::loader::macho::*;
    use std::mem::size_of;

    let mut buf = Vec::new();

    // Base do espaço de endereçamento iOS ARM64
    const GUEST_BASE: u64 = 0x100000000;

    // Código guest ARM64 (position-independent):
    // write(1, msg, 18)
    // exit(0)
    // msg: "hello from guest\n"
    let guest_code: [u8; 56] = [
        // write(1, msg, 18)
        // mov x0, #1          -> fd = 1 (stdout)
        0x20, 0x00, 0x80, 0xd2,  // mov x0, #1
        // adr x1, msg        -> x1 = address of message
        0x08, 0x00, 0x00, 0x10,  // adr x1, #8 (msg at offset 8 from here)
        // mov x2, #18        -> length
        0x52, 0x04, 0x80, 0xd2,  // mov x2, #18
        // mov x8, #4         -> syscall write
        0x28, 0x01, 0x00, 0xd2,  // mov x8, #4
        // brk #0x80          -> syscall
        0x01, 0x10, 0x20, 0xd4,  // brk #0x80
        
        // exit(0)
        // mov x0, #0
        0x00, 0x00, 0x80, 0xd2,  // mov x0, #0
        // mov x8, #1         -> syscall exit
        0x28, 0x00, 0x80, 0xd2,  // mov x8, #1
        // brk #0x80
        0x01, 0x10, 0x20, 0xd4,  // brk #0x80
        
        // Message: "hello from guest\n" (18 bytes)
        0x68, 0x65, 0x6c, 0x6c, 0x6f, 0x20, 0x66, 0x72,  // "hello fr"
        0x6f, 0x6d, 0x20, 0x67, 0x75, 0x65, 0x73, 0x74,  // "om guest"
        0x0a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,  // "\n" + padding
    ];

    // Mach header 64
    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_EXECUTE,
        ncmds: 2, // LC_SEGMENT_64 + LC_MAIN
        sizeofcmds: (size_of::<LoadCommand>() + size_of::<SegmentCommand64>() + 
                     size_of::<LoadCommand>() + size_of::<EntryPointCommand>()) as u32,
        flags: 0,
        reserved: 0,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &header as *const MachHeader64 as *const u8,
            size_of::<MachHeader64>(),
        ));
    }

    // LoadCommand para LC_SEGMENT_64
    let seg_load_cmd = LoadCommand {
        cmd: LC_SEGMENT_64,
        cmdsize: (size_of::<LoadCommand>() + size_of::<SegmentCommand64>()) as u32,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &seg_load_cmd as *const LoadCommand as *const u8,
            size_of::<LoadCommand>(),
        ));
    }

    // LC_SEGMENT_64 para __TEXT
    // fileoff aponta para onde os dados do segmento estão no arquivo (após header + load commands)
    let header_and_loadcmds_size = size_of::<MachHeader64>() + 
        (size_of::<LoadCommand>() + size_of::<SegmentCommand64>()) + 
        (size_of::<LoadCommand>() + size_of::<EntryPointCommand>());
    
    let mut segname = [0u8; 16];
    segname[..b"__TEXT".len()].copy_from_slice(b"__TEXT");
    let seg = SegmentCommand64 {
        cmd: LC_SEGMENT_64,
        cmdsize: size_of::<SegmentCommand64>() as u32,
        segname,
        vmaddr: GUEST_BASE + 0x1000,
        vmsize: 0x1000,
        fileoff: header_and_loadcmds_size as u64,  // Dados do segmento após load commands
        filesize: guest_code.len() as u64,
        maxprot: 7, // RWX
        initprot: 5, // RX
        nsects: 0,
        flags: 0,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &seg as *const SegmentCommand64 as *const u8,
            size_of::<SegmentCommand64>(),
        ));
    }

    // LoadCommand para LC_MAIN
    let main_load_cmd = LoadCommand {
        cmd: LC_MAIN,
        cmdsize: (size_of::<LoadCommand>() + size_of::<EntryPointCommand>()) as u32,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &main_load_cmd as *const LoadCommand as *const u8,
            size_of::<LoadCommand>(),
        ));
    }

    // LC_MAIN
    let main_cmd = EntryPointCommand {
        cmd: LC_MAIN,
        cmdsize: size_of::<EntryPointCommand>() as u32,
        entryoff: 0, // Entry point at segment base (vmaddr)
        stacksize: 0,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &main_cmd as *const EntryPointCommand as *const u8,
            size_of::<EntryPointCommand>(),
        ));
    }

    // Padding para alinhar dados do segmento
    while buf.len() % 16 != 0 {
        buf.push(0);
    }
    // Dados do segmento (código + mensagem)
    buf.extend_from_slice(&guest_code);

    // Padding final
    while buf.len() % 16 != 0 {
        buf.push(0);
    }

    buf
}

fn main() {
    println!("=== ZOLD ARM ikernel - Teste de execução guest ===");
    
    let macho_data = create_test_macho();
    println!("Mach-O de teste criado: {} bytes", macho_data.len());
    
    // Verificar parsing
    let guest_mem = Arc::new(create_default_guest_memory());
    match Loader::load_into_memory(&macho_data, &guest_mem) {
        Ok(entry) => {
            println!("Mach-O carregado com sucesso!");
            println!("Entry point: 0x{:x}", entry);
            
            // Debug: imprimir segmentos parseados
            let parsed = Loader::parse(&macho_data).unwrap();
            println!("Segmentos parseados:");
            for seg in &parsed.segments {
                println!("  {}: vmaddr=0x{:x}, vmsize=0x{:x}, fileoff=0x{:x}, filesize=0x{:x}, initprot={}", 
                         seg.name, seg.vmaddr, seg.vmsize, seg.fileoff, seg.filesize, seg.initprot);
            }
            println!("Entry point (raw): {:?}", parsed.entry_point);
            
            // Verificar se código foi copiado
            let mut code_buf = [0u8; 32];
            match guest_mem.read(entry, &mut code_buf) {
                Ok(_) => {
                    println!("Primeiros 32 bytes do entry point:");
                    for (i, chunk) in code_buf.chunks(4).enumerate() {
                        let val = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                        println!("  0x{:08x}: 0x{:08x}", entry + i as u64 * 4, val);
                    }
                }
                Err(e) => println!("Erro ao ler entry point: {:?}", e),
            }
        }
        Err(e) => {
            eprintln!("Falha ao carregar Mach-O: {:?}", e);
            std::process::exit(1);
        }
    }
    
    // Tentar executar (requer host ARM64)
    #[cfg(target_arch = "aarch64")]
    {
        println!("\n--- Iniciando execução guest ---");
        let mut runtime = Runtime::new();
        match runtime.load_and_run(&macho_data) {
            Ok(exit_code) => println!("Guest exited with code: {}", exit_code),
            Err(e) => eprintln!("Erro na execução: {}", e),
        }
    }
    
    #[cfg(not(target_arch = "aarch64"))]
    {
        println!("\n[Info] Execução guest requer host ARM64 (trampoline assembly apenas para aarch64)");
        println!("Para testar no Moto G35 5G:");
        println!("  1. cd zold-arm-ikernel");
        println!("  2. rustup target add aarch64-linux-android");
        println!("  3. Configure .cargo/config.toml com caminhos do NDK");
        println!("  4. cargo build --target aarch64-linux-android --release");
        println!("  5. Integre libzold_arm_ikernel.so no APK Android");
    }
    
    println!("\n=== Teste concluído ===");
}
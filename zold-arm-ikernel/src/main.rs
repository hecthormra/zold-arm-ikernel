// SPDX-License-Identifier: GPL-3.0-or-later

use zold_arm_ikernel::runtime::Runtime;

fn main() {
    let mut rt = Runtime::new();
    println!("ZOLD ARM ikernel - protótipo de runtime ARM64");
    println!("Carregando binário Mach-O de teste...");
    
    // Exemplo: criar um binário Mach-O mínimo "hello world" que faz write+exit
    // Por enquanto, apenas demonstra a estrutura
    println!("Runtime inicializado com memória guest em 0x100000000 (4GB)");
    println!("Entry point dummy: 0x1000");
    println!("NOTA: Execução real de código guest requer trampoline assembly (pendente)");
    
    // Demonstração de carregamento Mach-O (sem execução)
    let test_macho = create_test_macho();
    match rt.load_and_run(&test_macho) {
        Ok(code) => println!("Programa saiu com código: {}", code),
        Err(e) => println!("Erro (esperado): {}", e),
    }
}

/// Cria um binário Mach-O ARM64 mínimo para teste (apenas header + LC_MAIN).
/// Usa endereços no espaço do guest (base 0x100000000).
/// Inclui LoadCommand wrappers corretos.
fn create_test_macho() -> Vec<u8> {
    use zold_arm_ikernel::loader::macho::*;
    use std::mem::size_of;
    
    let mut buf = Vec::new();
    
    // Base do espaço de endereçamento iOS ARM64
    const GUEST_BASE: u64 = 0x100000000;
    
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
    
    // LC_SEGMENT_64 para __TEXT (sem dados de arquivo - apenas memória zerada)
    let mut segname = [0u8; 16];
    segname[..b"__TEXT".len()].copy_from_slice(b"__TEXT");
    let seg = SegmentCommand64 {
        cmd: LC_SEGMENT_64,
        cmdsize: size_of::<SegmentCommand64>() as u32,
        segname,
        vmaddr: GUEST_BASE + 0x1000,  // Endereço no espaço do guest
        vmsize: 0x1000,
        fileoff: 0,
        filesize: 0, // Sem dados no arquivo - zero fill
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
        entryoff: 0x1000, // Offset relativo à base do segmento
        stacksize: 0,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &main_cmd as *const EntryPointCommand as *const u8,
            size_of::<EntryPointCommand>(),
        ));
    }
    
    buf
}

// SPDX-License-Identifier: GPL-3.0-or-later

//! zold-arm-ikernel — Binary de teste e demonstração.
//!
//! Modos:
//! - sem argumentos: roda o teste embutido (hello, instrução ilegal, carry/errno).
//! - `--guest FILE`: executa um Mach-O ARM64 fornecido (o guest deve usar x16).
//! - `--bundle DIR [--main FILE]`: carrega um bundle iOS (executável + dylibs).

use zold_arm_ikernel::loader::macho::{
    EntryPointCommand, FT_EXECUTE, LC_MAIN, LC_SEGMENT_64, MachHeader64,
    SegmentCommand64, CPU_SUBTYPE_ARM64_ALL, CPU_TYPE_ARM64, MH_MAGIC_64_LE,
};
use zold_arm_ikernel::loader::{Loader, ParsedMachO};
#[cfg(target_arch = "aarch64")]
use zold_arm_ikernel::runtime::Runtime;

/// Base do espaço de endereçamento iOS ARM64.
#[cfg(target_arch = "aarch64")]
const GUEST_BASE: u64 = 0x100000000;

/// Guest hello: write(1, "hello from guest\n", 17) com x16=4; exit(0) com x16=1.
#[cfg(target_arch = "aarch64")]
const HELLO_CODE: &[u8] = &[
    0x20, 0x00, 0x80, 0xd2, 0xe1, 0x00, 0x00, 0x10, 0x22, 0x02, 0x80, 0xd2, 0x90, 0x00, 0x80, 0xd2,
    0x00, 0x10, 0x20, 0xd4, 0x00, 0x00, 0x80, 0xd2, 0x30, 0x00, 0x80, 0xd2, 0x00, 0x10, 0x20, 0xd4,
    0x68, 0x65, 0x6c, 0x6c, 0x6f, 0x20, 0x66, 0x72, 0x6f, 0x6d, 0x20, 0x67, 0x75, 0x65, 0x73, 0x74,
    0x0a,
];

/// Guest com instrução indefinida (`udf #0` = 0x00000000): deve ser rejeitada
/// pelo handler como trap inválido (SIGILL), não tratada como syscall.
#[cfg(target_arch = "aarch64")]
const ILLEGAL_CODE: &[u8] = &[0x00, 0x00, 0x00, 0x00];

/// Guest de carry/errno: write(-1, "x", 1) deve retornar -EBADF (0x...f7) e
/// setar o CARRY (PSTATE bit 29); o guest verifica `b.cs` e `x0 == -9` e
/// só então imprime CARRYOK e sai 0.
#[cfg(target_arch = "aarch64")]
const CARRY_CODE: &[u8] = &[
    0x00, 0x00, 0x80, 0x92, 0x90, 0x00, 0x80, 0xd2, 0x81, 0x02, 0x00, 0x10, 0x22, 0x00, 0x80, 0xd2,
    0x00, 0x10, 0x20, 0xd4, 0x42, 0x00, 0x00, 0x54, 0x0d, 0x00, 0x00, 0x14, 0x1f, 0x24, 0x00, 0xb1,
    0x61, 0x01, 0x00, 0x54, 0x20, 0x00, 0x80, 0xd2, 0x81, 0x01, 0x00, 0x30, 0x02, 0x01, 0x80, 0xd2,
    0x90, 0x00, 0x80, 0xd2, 0x00, 0x10, 0x20, 0xd4, 0x1f, 0x20, 0x00, 0xf1, 0x81, 0x00, 0x00, 0x54,
    0x00, 0x00, 0x80, 0xd2, 0x30, 0x00, 0x80, 0xd2, 0x00, 0x10, 0x20, 0xd4, 0x20, 0x00, 0x80, 0xd2,
    0x30, 0x00, 0x80, 0xd2, 0x00, 0x10, 0x20, 0xd4, 0x78, 0x43, 0x41, 0x52, 0x52, 0x59, 0x4f, 0x4b,
    0x0a,
];

/// Embrulha um blob flat (código + dados) em um Mach-O executável ARM64
/// com um único segmento __TEXT em 0x100001000 (RWX) e LC_MAIN entryoff=0.
#[cfg(target_arch = "aarch64")]
fn build_macho(code: &[u8]) -> Vec<u8> {
    use std::mem::size_of;

    let mut buf = Vec::new();
    let seg_vmsize = 0x1000u64.max((code.len() as u64 + 0xfff) & !0xfff);

    let load_cmds_size = size_of::<SegmentCommand64>() + size_of::<EntryPointCommand>();
    let data_off = (size_of::<MachHeader64>() + load_cmds_size + 15) & !15;

    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_EXECUTE,
        ncmds: 2,
        sizeofcmds: load_cmds_size as u32,
        flags: 0,
        reserved: 0,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(&header as *const MachHeader64 as *const u8, size_of::<MachHeader64>())
    });

    let mut segname = [0u8; 16];
    segname[..b"__TEXT".len()].copy_from_slice(b"__TEXT");
    let seg = SegmentCommand64 {
        cmd: LC_SEGMENT_64,
        cmdsize: size_of::<SegmentCommand64>() as u32,
        segname,
        vmaddr: GUEST_BASE + 0x1000,
        vmsize: seg_vmsize,
        fileoff: data_off as u64,
        filesize: code.len() as u64,
        maxprot: 7, // RWX
        initprot: 7, // RWX (o guest pode ter dados no mesmo segmento)
        nsects: 0,
        flags: 0,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(&seg as *const SegmentCommand64 as *const u8, size_of::<SegmentCommand64>())
    });

    let main_cmd = EntryPointCommand {
        cmd: LC_MAIN,
        cmdsize: size_of::<EntryPointCommand>() as u32,
        entryoff: 0,
        stacksize: 0,
    };
    buf.extend_from_slice(unsafe {
        std::slice::from_raw_parts(&main_cmd as *const EntryPointCommand as *const u8, size_of::<EntryPointCommand>())
    });

    while buf.len() < data_off {
        buf.push(0);
    }
    buf.extend_from_slice(code);
    while buf.len() % 16 != 0 {
        buf.push(0);
    }
    buf
}

/// Endereço absoluto de entrada: vmaddr(__TEXT) + entryoff (LC_MAIN).
/// O parser guarda entryoff relativo ao __TEXT; usar o primeiro segmento
/// executável só como fallback para objetos sem __TEXT nomeado.
fn absolute_entry(parsed: &ParsedMachO) -> u64 {
    let entryoff = parsed.entry_point.unwrap_or(0);
    let text_vmaddr = parsed
        .segments
        .iter()
        .find(|s| s.name == "__TEXT")
        .or_else(|| parsed.segments.iter().find(|s| s.initprot & 4 != 0))
        .map(|s| s.vmaddr)
        .unwrap_or(0);
    text_vmaddr + entryoff
}

/// Executa um guest capturando stdout/stderr em um arquivo temporário.
/// Retorna (código de saída, saída capturada).
#[cfg(target_arch = "aarch64")]
fn run_captured(macho: &[u8]) -> Result<(i32, String), String> {
    let path = std::env::temp_dir().join(format!("zold_builtin_{}.out", std::process::id()));
    let path_str = path
        .to_str()
        .ok_or_else(|| "caminho temporário não-UTF-8".to_string())?;
    let cpath = std::ffi::CString::new(path_str)
        .map_err(|e| format!("caminho inválido: {e}"))?;
    let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_CREAT | libc::O_TRUNC | libc::O_WRONLY, 0o644) };
    if fd < 0 {
        return Err(format!(
            "falha ao criar arquivo de saída: {}",
            std::io::Error::last_os_error()
        ));
    }
    let saved_out = unsafe { libc::dup(1) };
    let saved_err = unsafe { libc::dup(2) };
    if saved_out < 0 || saved_err < 0 {
        return Err("falha ao duplicar stdout/stderr".into());
    }
    unsafe {
        libc::dup2(fd, 1);
        libc::dup2(fd, 2);
        libc::close(fd);
    }

    let result = Runtime::new().load_and_run(macho);

    unsafe {
        libc::dup2(saved_out, 1);
        libc::dup2(saved_err, 2);
        libc::close(saved_out);
        libc::close(saved_err);
    }
    let output = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    result.map(|code| (code, output))
}

/// Teste embutido: executa guests reais e verifica saída/comportamento.
#[cfg(target_arch = "aarch64")]
fn builtin_test() -> Result<(), String> {
    // 1) hello: a saída capturada deve ser exatamente a esperada.
    let hello = build_macho(HELLO_CODE);
    let (code, out) = run_captured(&hello)?;
    if code != 0 {
        return Err(format!("hello: exit code {}", code));
    }
    if out != "hello from guest\n" {
        return Err(format!("hello: saída inesperada {:?}", out));
    }
    println!("ok: hello imprimiu a saída esperada");

    // 2) instrução ilegal (udf #0): o handler deve recusar o trap, não
    //    tratá-lo como syscall. Esperado: erro contendo SIGILL/pc.
    let illegal = build_macho(ILLEGAL_CODE);
    match run_captured(&illegal) {
        Ok((code, out)) => {
            return Err(format!(
                "illegal: executou sem erro (code={}, out={:?})",
                code, out
            ))
        }
        Err(e) => {
            if !e.contains("SIGILL") && !e.contains("trap inválido") {
                return Err(format!("illegal: erro inesperado: {}", e));
            }
            println!("ok: instrução ilegal rejeitada ({})", e);
        }
    };

    // 3) carry/errno: write(-1) => -EBADF + carry; o guest só imprime CARRYOK
    //    se `b.cs` e `x0 == -9` estiverem corretos.
    let carry = build_macho(CARRY_CODE);
    let (code, out) = run_captured(&carry)?;
    if code != 0 {
        return Err(format!("carry: exit code {}", code));
    }
    if out != "CARRYOK\n" {
        return Err(format!("carry: saída inesperada {:?}", out));
    }
    println!("ok: errno negativo em x0 + carry bit 29 validados");

    println!("builtin test: OK");
    Ok(())
}

#[cfg(not(target_arch = "aarch64"))]
fn builtin_test() -> Result<(), String> {
    println!("[skip] teste embutido de execução requer host ARM64 (use qemu-aarch64 ou device ARM64)");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let guest_path = args
        .iter()
        .position(|a| a == "--guest" || a == "-g")
        .and_then(|i| args.get(i + 1).cloned());
    let bundle_root = args
        .iter()
        .position(|a| a == "--bundle")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    let main_path = args
        .iter()
        .position(|a| a == "--main")
        .and_then(|i| args.get(i + 1))
        .cloned();

    // Bundle iOS: executável + dylibs (dyld_shared_cache extraído).
    if let Some(root) = bundle_root {
        let main = match main_path {
            Some(p) => {
                let path = std::path::Path::new(&p);
                if path.is_absolute() {
                    p
                } else {
                    root.join(path).to_string_lossy().to_string()
                }
            }
            None => root.join("bin/ps").to_string_lossy().to_string(),
        };
        let main_data = match std::fs::read(&main) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("Falha ao ler executável {}: {}", main, e);
                std::process::exit(1);
            }
        };
        println!("=== ZOLD ARM ikernel - bundle iOS ===");
        println!("Bundle: {} | main: {} ({} bytes)", root.display(), main, main_data.len());
        match Loader::parse(&main_data) {
            Ok(parsed) => {
                println!("Entry point: 0x{:x}", absolute_entry(&parsed));
                println!("Dependências: {}", parsed.dylibs.join(", "));
            }
            Err(e) => println!("Parser: {:?}", e),
        }
        #[cfg(target_arch = "aarch64")]
        {
            let exe_name = std::path::Path::new(&main)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("ps")
                .to_string();
            let mut runtime = Runtime::new_bundle();
            match runtime.load_and_run_bundle(&main_data, root.as_path(), &exe_name) {
                Ok(code) => println!("Guest exited with code: {}", code),
                Err(e) => eprintln!("Erro na execução: {}", e),
            }
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            println!("\n[Info] Execução guest requer host ARM64 (trampoline assembly apenas para aarch64)");
        }
        println!("\n=== Teste concluído ===");
        return;
    }

    // Executa um guest fornecido (deve usar x16 no número da syscall).
    if let Some(path) = guest_path {
        let macho_data = match std::fs::read(&path) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("Falha ao ler {}: {}", path, e);
                std::process::exit(1);
            }
        };
        println!("=== ZOLD ARM ikernel - execução guest ===");
        println!("Guest: {} ({} bytes)", path, macho_data.len());
        match Loader::parse(&macho_data) {
            Ok(parsed) => println!("Entry point: 0x{:x}", absolute_entry(&parsed)),
            Err(e) => println!("Parser: {:?}", e),
        }
        #[cfg(target_arch = "aarch64")]
        {
            let mut runtime = Runtime::new();
            match runtime.load_and_run(&macho_data) {
                Ok(exit_code) => println!("Guest exited with code: {}", exit_code),
                Err(e) => eprintln!("Erro na execução: {}", e),
            }
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            println!("[Info] Execução guest requer host ARM64 (trampoline assembly apenas para aarch64)");
        }
        println!("\n=== Teste concluído ===");
        return;
    }

    // Teste embutido (padrão).
    if let Err(e) = builtin_test() {
        eprintln!("builtin test: FALHOU: {}", e);
        std::process::exit(1);
    }
}
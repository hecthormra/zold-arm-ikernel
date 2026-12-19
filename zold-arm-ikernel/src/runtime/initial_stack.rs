// SPDX-License-Identifier: GPL-3.0-or-later

//! Stack inicial no layout ABI Darwin/arm64.
//!
//! No entrypoint, o guest espera em `sp`:
//!
//! ```text
//! sp + 0   : argc
//! sp + 8   : argv[0]
//! sp + 16  : NULL (terminador de argv)
//! sp + 24  : envp[0] (NULL aqui: ambiente vazio)
//! sp + 32  : auxv (pares tipo/valor, terminado em AT_NULL)
//! ```
//!
//! As strings (nome executável, "arm64", 16 bytes de AT_RANDOM) ficam acima
//! (endereços maiores) do bloco de ponteiros. O runtime monta isso após
//! carregar o Mach-O e antes de transferir o controle ao guest.

use crate::memory::guest::{GuestMemory, GuestMemError};

/// Tamanho de página do guest Darwin arm64 (iOS/macOS em ARM64).
pub const GUEST_PAGE_SIZE: u64 = 16 * 1024;

/// Auxv (números compatíveis com o auxv POSIX genérico usado pelo Darwin).
const AT_NULL: u64 = 0;
const AT_PLATFORM: u64 = 15;
const AT_PAGESZ: u64 = 6;
const AT_HWCAP: u64 = 16;
const AT_CLKTCK: u64 = 17;
const AT_ENTRY: u64 = 9;
const AT_UID: u64 = 11;
const AT_EUID: u64 = 12;
const AT_GID: u64 = 13;
const AT_EGID: u64 = 14;
const AT_SECURE: u64 = 23;
const AT_RANDOM: u64 = 25;
const AT_EXECFN: u64 = 31;

pub struct InitialStack {
    /// Valor de `sp` no entrypoint (aponta para `argc`).
    pub sp: u64,
    pub argc: u64,
    /// Ponteiro para `argv[0]` (argv termina em NULL).
    pub argv: u64,
    /// Ponteiro para `envp[0]` (ambiente vazio: primeiro slot é NULL).
    pub envp: u64,
}

fn err(e: GuestMemError) -> String {
    format!("Falha de memória do guest ao montar a stack inicial: {:?}", e)
}

/// Preenche `len` bytes pseudo-aleatórios (xorshift64*). Serve para
/// AT_RANDOM; não é criptográfico.
fn random_bytes(len: usize) -> Vec<u8> {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ ((std::process::id() as u64) << 32)
        ^ 0x9e37_79b9_7f4a_7c15;
    let mut x = seed | 1;
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.extend_from_slice(&x.to_le_bytes());
    }
    out.truncate(len);
    out
}

fn push_cstring(
    mem: &GuestMemory,
    stack_base: u64,
    sp: &mut u64,
    bytes: &[u8],
) -> Result<u64, String> {
    let len = bytes.len() + 1;
    let aligned = ((len + 15) & !15) as u64;
    let new_sp = sp.checked_sub(aligned).ok_or("underflow da stack")?;
    if new_sp < stack_base {
        return Err("stack insuficiente para a string inicial".into());
    }
    let mut buf = vec![0u8; aligned as usize];
    buf[..bytes.len()].copy_from_slice(bytes);
    // O byte restante (NUL) já é zero em `buf`.
    mem.write(new_sp, &buf)
        .map_err(|e| format!("Falha ao escrever string na stack: {:?}", e))?;
    *sp = new_sp;
    Ok(new_sp)
}

/// Monta a stack inicial e devolve os registradores de entrada.
///
/// `stack_base`/`stack_size` descrevem a região já mapeada de stack (RW).
/// `entry` é o endereço de entrada do guest e `exe_name` é argv[0]/AT_EXECFN.
pub fn setup_initial_stack(
    mem: &GuestMemory,
    stack_base: u64,
    stack_size: u64,
    entry: u64,
    exe_name: &str,
) -> Result<InitialStack, String> {
    if stack_size == 0 {
        return Err("tamanho de stack zero".into());
    }
    let stack_top = stack_base
        .checked_add(stack_size)
        .ok_or("overflow ao calcular o topo da stack")?;
    if stack_top > 0x3000_00000 {
        return Err("stack fora do espaco de enderecamento do guest".into());
    }

    let mut sp = stack_top;

    // Strings primeiro (acima), depois os ponteiros (abaixo).
    let exe_ptr = push_cstring(mem, stack_base, &mut sp, exe_name.as_bytes())?;
    let platform_ptr = push_cstring(mem, stack_base, &mut sp, b"arm64")?;

    // AT_RANDOM: 16 bytes para a tentativa de ASLR do guest.
    sp = (sp - 16) & !15;
    if sp < stack_base {
        return Err("stack insuficiente para AT_RANDOM".into());
    }
    let random = random_bytes(16);
    mem.write(sp, &random)
        .map_err(|e| format!("Falha ao escrever AT_RANDOM: {:?}", e))?;
    let random_ptr = sp;

    // Auxv. A ordem não importa; termina em AT_NULL.
    let auxv: [(u64, u64); 13] = [
        (AT_PLATFORM, platform_ptr),
        (AT_PAGESZ, GUEST_PAGE_SIZE),
        (AT_HWCAP, 0),
        (AT_CLKTCK, 100),
        (AT_ENTRY, entry),
        (AT_UID, 0),
        (AT_EUID, 0),
        (AT_GID, 0),
        (AT_EGID, 0),
        (AT_SECURE, 0),
        (AT_RANDOM, random_ptr),
        (AT_EXECFN, exe_ptr),
        (AT_NULL, 0),
    ];

    // Layout baixo -> alto: argc, argv[0], argv NULL, envp NULL, auxv...
    let mut layout: Vec<u64> = Vec::with_capacity(4 + auxv.len() * 2);
    layout.push(1); // argc (este prototipo passa um argumento)
    layout.push(exe_ptr); // argv[0]
    layout.push(0); // fim de argv
    layout.push(0); // fim de envp (ambiente vazio)
    for (k, v) in auxv {
        layout.push(k);
        layout.push(v);
    }

    let total = (layout.len() * 8) as u64;
    let aligned_total = (total + 15) & !15;
    let new_sp = sp.checked_sub(aligned_total).ok_or("underflow da stack")?;
    if new_sp < stack_base {
        return Err("stack insuficiente para argc/argv/envp/auxv".into());
    }
    let bytes: Vec<u8> = layout.iter().flat_map(|w| w.to_le_bytes()).collect();
    mem.write(new_sp, &bytes)
        .map_err(|e| format!("Falha ao escrever a stack inicial: {:?}", e))?;

    Ok(InitialStack {
        sp: new_sp,
        argc: 1,
        argv: new_sp + 8,
        envp: new_sp + 24,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::guest::{create_default_guest_memory, PROT_READ, PROT_WRITE};

    const STACK_BASE: u64 = 0x1F0000000;
    const STACK_SIZE: u64 = 0x100_000;

    fn read_cstring(mem: &GuestMemory, mut addr: u64) -> String {
        let mut s = String::new();
        loop {
            let b = mem.read_u8(addr).unwrap();
            if b == 0 {
                break;
            }
            s.push(b as char);
            addr += 1;
        }
        s
    }

    #[test]
    fn test_initial_stack_layout() {
        // Serializa com os outros testes de memória: o GuestMemory usa o mesmo
        // range de endereços host, e testes sem lock poderiam sobrescrever
        // buffers de outro teste (ex.: caminhos de arquivos temporários).
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        mem.map(STACK_BASE, STACK_SIZE, PROT_READ | PROT_WRITE)
            .expect("mapear stack de teste");

        let entry = 0x1234_5678;
        let s = setup_initial_stack(&mem, STACK_BASE, STACK_SIZE, entry, "zold-test")
            .expect("montar stack inicial");

        // argc
        assert_eq!(mem.read_u64(s.sp).unwrap(), 1);
        // argv[0] aponta para a string dentro da stack; argv[1] é o terminador
        let argv0 = mem.read_u64(s.argv).unwrap();
        assert!(argv0 >= s.sp && argv0 < s.sp + 0x10000, "argv[0] fora da stack: {argv0:#x}");
        assert_eq!(mem.read_u64(s.argv + 8).unwrap(), 0);
        // envp vazio (NULL imediatamente)
        assert_eq!(mem.read_u64(s.envp).unwrap(), 0);
        // argv[0] / AT_EXECFN apontam para a string "zold-test"
        assert_eq!(read_cstring(&mem, argv0), "zold-test");

        // Percorre o auxv a partir de envp + 8 (depois do NULL de envp).
        let mut av = s.envp + 8;
        let mut saw_pagesz = false;
        let mut saw_entry = false;
        let mut saw_random = false;
        let mut saw_execfn = false;
        loop {
            let key = mem.read_u64(av).unwrap();
            let val = mem.read_u64(av + 8).unwrap();
            if key == AT_NULL {
                break;
            }
            match key {
                AT_PAGESZ => {
                    assert_eq!(val, GUEST_PAGE_SIZE);
                    saw_pagesz = true;
                }
                AT_ENTRY => {
                    assert_eq!(val, entry);
                    saw_entry = true;
                }
                AT_RANDOM => {
                    saw_random = true;
                    let mut buf = [0u8; 16];
                    mem.read(val, &mut buf).unwrap();
                    assert!(buf.iter().any(|&b| b != 0), "AT_RANDOM nao esta zerado");
                }
                AT_EXECFN => {
                    saw_execfn = true;
                    assert_eq!(read_cstring(&mem, val), "zold-test");
                }
                AT_UID | AT_EUID | AT_GID | AT_EGID => assert_eq!(val, 0),
                AT_SECURE => assert_eq!(val, 0),
                AT_PLATFORM => assert_eq!(read_cstring(&mem, val), "arm64"),
                _ => {}
            }
            av += 16;
        }
        assert!(saw_pagesz && saw_entry && saw_random && saw_execfn);
    }

    #[test]
    fn test_initial_stack_tiny_returns_error() {
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        // 256 bytes de stack nao cabem strings + auxv.
        mem.map(STACK_BASE, 0x1000, PROT_READ | PROT_WRITE)
            .expect("mapear stack pequena");
        let err = setup_initial_stack(&mem, STACK_BASE, 0x100, 0x41414141, "x");
        assert!(err.is_err(), "esperava erro de stack insuficiente");
    }
}
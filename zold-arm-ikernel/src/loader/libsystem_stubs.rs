// SPDX-License-Identifier: GPL-3.0-or-later

//! Stubs de assembly AArch64 para funções da libSystem ausentes da tabela de
//! símbolos do `dyld_shared_cache` extraído.

/// Número da syscall BSD/Darwin para `exit`.
pub const SYS_EXIT: u32 = 1;
/// Número da syscall BSD/Darwin para `write`.
pub const SYS_WRITE: u32 = 4;
/// Número da syscall BSD/Darwin para `getpid`.
pub const SYS_GETPID: u32 = 20;
/// Número da syscall BSD/Darwin para `getuid`.
pub const SYS_GETUID: u32 = 24;
/// Número da syscall BSD/Darwin para `geteuid`.
pub const SYS_GETEUID: u32 = 25;
/// Número da syscall BSD/Darwin para `getgid`.
pub const SYS_GETGID: u32 = 47;
/// Número da syscall BSD/Darwin para `getegid`.
pub const SYS_GETEGID: u32 = 43;
/// Número da syscall BSD/Darwin para `getppid`.
pub const SYS_GETPPID: u32 = 39;
/// Número da syscall BSD/Darwin para `access`.
pub const SYS_ACCESS: u32 = 33;
/// Número da syscall BSD/Darwin para `ioctl`.
pub const SYS_IOCTL: u32 = 54;
/// Número da syscall BSD/Darwin para `gettimeofday`.
pub const SYS_GETTIMEOFDAY: u32 = 116;
/// Número da syscall BSD/Darwin para `time`.
pub const SYS_TIME: u32 = 131;

/// Codificação AArch64 de `brk #0x80`.
const BRK_80: u32 = 0xd420_1000;
/// Codificação AArch64 de `ret`.
const RET: u32 = 0xd65f_03c0;

/// Gera `mov x16, #imm; brk #0x80` (sem ret) — usado por `_exit`.
fn syscall_no_ret(imm: u32) -> Vec<u8> {
    let mov = 0xd280_0000u32 | ((imm & 0xffff) << 5) | 0x10;
    [mov.to_le_bytes(), BRK_80.to_le_bytes()].concat()
}

/// Gera `mov x16, #imm; brk #0x80; ret` — usado por syscalls com retorno.
fn syscall_with_ret(imm: u32) -> Vec<u8> {
    let mut b = syscall_no_ret(imm);
    b.extend_from_slice(&RET.to_le_bytes());
    b
}

/// Stubs conhecidos: nome do símbolo -> bytes de máquina AArch64.
/// O endereço de cada stub é atribuído dinamicamente em
/// `stub_addresses()`.
pub fn stub_bytes() -> Vec<(String, Vec<u8>)> {
    vec![
        ("_exit".to_string(), syscall_no_ret(SYS_EXIT)),
        ("_write".to_string(), syscall_with_ret(SYS_WRITE)),
        ("_getpid".to_string(), syscall_with_ret(SYS_GETPID)),
        ("_getuid".to_string(), syscall_with_ret(SYS_GETUID)),
        ("_geteuid".to_string(), syscall_with_ret(SYS_GETEUID)),
        ("_getgid".to_string(), syscall_with_ret(SYS_GETGID)),
        ("_getegid".to_string(), syscall_with_ret(SYS_GETEGID)),
        ("_getppid".to_string(), syscall_with_ret(SYS_GETPPID)),
        ("_access".to_string(), syscall_with_ret(SYS_ACCESS)),
        ("_ioctl".to_string(), syscall_with_ret(SYS_IOCTL)),
        ("_gettimeofday".to_string(), syscall_with_ret(SYS_GETTIMEOFDAY)),
        ("_time".to_string(), syscall_with_ret(SYS_TIME)),
    ]
}

/// Endereço base da região de stubs (dentro do espaço de endereçamento do
/// guest, abaixo de qualquer imagem carregada).
pub const STUB_BASE: u64 = 0x2e0000000;

/// Alinha o tamanho de um stub para 4 bytes.
pub fn stub_len(bytes: &[u8]) -> usize {
    (bytes.len() + 3) & !3
}

/// Retorna o mapeamento símbolo -> endereço para todos os stubs, atribuindo
/// endereços contíguos a partir de `STUB_BASE`.
pub fn stub_addresses() -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut addr = STUB_BASE;
    for (name, bytes) in stub_bytes() {
        out.push((name.clone(), addr));
        addr += stub_len(&bytes) as u64;
    }
    out
}

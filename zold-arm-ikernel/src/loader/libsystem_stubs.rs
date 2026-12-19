// SPDX-License-Identifier: GPL-3.0-or-later

//! Stubs de assembly AArch64 para funções da libSystem ausentes da tabela de
//! símbolos do `dyld_shared_cache` extraído.
//!
//! Cada stub coloca o número da syscall BSD/Darwin em `x16` e executa
//! `brk #0x80`, que é interceptado pelo runtime e dispatchado como syscall
//! Darwin. `_exit` não termina com `ret` (o runtime captura o exit code).
//! `_putchar` e `_puts` escrevem no stdout do host via syscall `write(2)`.
//!
//! Os bytes abaixo foram gerados com `aarch64-linux-gnu-as` e os offsets de
//! branch (cbz/b dentro de `_puts`) são válidos desde que a ordem e os
//! tamanhos dos stubs sejam mantidos exatamente como listados em
//! `stub_bytes()` (começando em `STUB_BASE`).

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

/// Endereço base da região de stubs (dentro do espaço de endereçamento do
/// guest, abaixo de qualquer imagem carregada).
pub const STUB_BASE: u64 = 0x2e0000000;

/// Alinha o tamanho de um stub para 4 bytes.
pub fn stub_len(bytes: &[u8]) -> usize {
    (bytes.len() + 3) & !3
}

/// Gera `mov x16, #imm; brk #0x80` (sem ret) — usado por `_exit`.
fn syscall_no_ret(imm: u32) -> Vec<u8> {
    let mov = 0xd280_0000u32 | ((imm & 0xffff) << 5) | 0x10;
    // Adiciona 2 NOPs para manter alinhamento de 16 bytes (mesmo tamanho
    // que no objeto montado, preservando offsets de branch de _puts).
    [mov.to_le_bytes(), BRK_80.to_le_bytes(), 0xd503201fu32.to_le_bytes(), 0xd503201fu32.to_le_bytes()].concat()
}

/// Gera `mov x16, #imm; brk #0x80; ret`.
fn syscall_with_ret(imm: u32) -> Vec<u8> {
    let mov = 0xd280_0000u32 | ((imm & 0xffff) << 5) | 0x10;
    [mov.to_le_bytes(), BRK_80.to_le_bytes(), RET.to_le_bytes()].concat()
}

/// Stubs conhecidos: nome do símbolo -> bytes de máquina AArch64.
/// A ordem e os tamanhos devem ser mantidos exatamente como gerados por
/// `aarch64-linux-gnu-as` (arquivo `all_stubs.S`), pois `_puts` contém
/// offsets de branch relativos (cbz/b) que dependem do layout.
pub fn stub_bytes() -> Vec<(String, Vec<u8>)> {
    // _exit: mov x16, #1; brk #0x80; nop; nop   (16 bytes)
    let _ = (SYS_EXIT, SYS_WRITE); // evita unused warning se necessário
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
        // _putchar: strb w0,[sp,#-16]!; mov x16,#4; mov x0,#1; mov x1,sp;
        //           mov x2,#1; brk #0x80; add sp,sp,#16; ret   (32 bytes)
        (
            "_putchar".to_string(),
            vec![
                0xe0, 0x0f, 0x1f, 0x38, // strb w0, [sp, #-16]!
                0x90, 0x00, 0x80, 0xd2, // mov x16, #4
                0x20, 0x00, 0x80, 0xd2, // mov x0, #1
                0xe1, 0x03, 0x00, 0x91, // mov x1, sp
                0x22, 0x00, 0x80, 0xd2, // mov x2, #1
                0x00, 0x10, 0x20, 0xd4, // brk #0x80
                0xff, 0x43, 0x00, 0x91, // add sp, sp, #16
                0xc0, 0x03, 0x5f, 0xd6, // ret
            ],
        ),
        // _puts: mov x3,x0; cbz x0,_puts_ret; _puts_loop: ldrb w2,[x3],#1;
        //        cbz w2,_puts_newline; strb w2,[sp,#-16]!; mov x16,#4;
        //        mov x0,#1; mov x1,sp; mov x2,#1; brk #0x80; add sp,sp,#16;
        //        b _puts_loop; _puts_newline: mov w2,#10; strb w2,[sp,#-16]!;
        //        mov x16,#4; mov x0,#1; mov x1,sp; mov x2,#1; brk #0x80;
        //        add sp,sp,#16; _puts_ret: ret   (84 bytes)
        (
            "_puts".to_string(),
            vec![
                0xe3, 0x03, 0x00, 0xaa, // mov x3, x0
                0x60, 0x02, 0x00, 0xb4, // cbz x0, _puts_ret  (offset +0x50)
                0x62, 0x14, 0x40, 0x38, // ldrb w2, [x3], #1
                0x22, 0x01, 0x00, 0x34, // cbz w2, _puts_newline (offset +0x48)
                0xe2, 0x0f, 0x1f, 0x38, // strb w2, [sp, #-16]!
                0x90, 0x00, 0x80, 0xd2, // mov x16, #4
                0x20, 0x00, 0x80, 0xd2, // mov x0, #1
                0xe1, 0x03, 0x00, 0x91, // mov x1, sp
                0x22, 0x00, 0x80, 0xd2, // mov x2, #1
                0x00, 0x10, 0x20, 0xd4, // brk #0x80
                0xff, 0x43, 0x00, 0x91, // add sp, sp, #16
                0xf7, 0xff, 0xff, 0x17, // b _puts_loop  (offset -0x28)
                0x42, 0x01, 0x80, 0x52, // mov w2, #10
                0xe2, 0x0f, 0x1f, 0x38, // strb w2, [sp, #-16]!
                0x90, 0x00, 0x80, 0xd2, // mov x16, #4
                0x20, 0x00, 0x80, 0xd2, // mov x0, #1
                0xe1, 0x03, 0x00, 0x91, // mov x1, sp
                0x22, 0x00, 0x80, 0xd2, // mov x2, #1
                0x00, 0x10, 0x20, 0xd4, // brk #0x80
                0xff, 0x43, 0x00, 0x91, // add sp, sp, #16
                0xc0, 0x03, 0x5f, 0xd6, // ret
            ],
        ),
    ]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stub_addresses_are_contiguous() {
        let addrs = stub_addresses();
        let mut last = STUB_BASE;
        for (name, addr) in &addrs {
            assert_eq!(*addr, last, "stub {name} não está contíguo");
            let bytes = stub_bytes().iter().find(|(n, _)| n == name).unwrap().1.clone();
            last += stub_len(&bytes) as u64;
        }
    }

    #[test]
    fn test_exit_stub_is_brk() {
        let bytes = stub_bytes().iter().find(|(n, _)| n == "_exit").unwrap().1.clone();
        assert_eq!(bytes.len(), 16);
        // mov x16, #1
        assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), 0xd280_0030);
        // brk #0x80
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), BRK_80);
    }

    #[test]
    fn test_putchar_stub_writes_stdout() {
        let bytes = stub_bytes().iter().find(|(n, _)| n == "_putchar").unwrap().1.clone();
        assert_eq!(bytes.len(), 32);
        // brk #0x80 presente
        assert!(bytes.windows(4).any(|w| u32::from_le_bytes(w.try_into().unwrap()) == BRK_80));
    }

    #[test]
    fn test_puts_stub_has_branch_offsets() {
        let bytes = stub_bytes().iter().find(|(n, _)| n == "_puts").unwrap().1.clone();
        assert_eq!(bytes.len(), 84);
        // cbz x0 presente (0xb4000260)
        assert!(bytes.windows(4).any(|w| u32::from_le_bytes(w.try_into().unwrap()) == 0xb400_0260));
        // b _puts_loop presente (0x17fffff7)
        assert!(bytes.windows(4).any(|w| u32::from_le_bytes(w.try_into().unwrap()) == 0x17ff_ff_f7));
    }
}

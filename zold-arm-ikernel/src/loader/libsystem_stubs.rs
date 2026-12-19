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
/// `aarch64-linux-gnu-as` (arquivos `all_stubs.S` e `more_stubs.S`), pois
/// `_puts` e `_printf` contêm offsets de branch relativos (cbz/b) que
/// dependem do layout dentro de cada stub.
pub fn stub_bytes() -> Vec<(String, Vec<u8>)> {
    vec![
        // _exit: mov x16, #1; brk #0x80; nop; nop   (16 bytes)
        ("_exit".to_string(), syscall_no_ret(SYS_EXIT)),
        // _write: mov x16, #4; brk #0x80; ret   (12 bytes)
        ("_write".to_string(), syscall_with_ret(SYS_WRITE)),
        // _getpid: mov x16, #20; brk #0x80; ret   (12 bytes)
        ("_getpid".to_string(), syscall_with_ret(SYS_GETPID)),
        // _getuid: mov x16, #24; brk #0x80; ret   (12 bytes)
        ("_getuid".to_string(), syscall_with_ret(SYS_GETUID)),
        // _geteuid: mov x16, #25; brk #0x80; ret   (12 bytes)
        ("_geteuid".to_string(), syscall_with_ret(SYS_GETEUID)),
        // _getgid: mov x16, #47; brk #0x80; ret   (12 bytes)
        ("_getgid".to_string(), syscall_with_ret(SYS_GETGID)),
        // _getegid: mov x16, #43; brk #0x80; ret   (12 bytes)
        ("_getegid".to_string(), syscall_with_ret(SYS_GETEGID)),
        // _getppid: mov x16, #39; brk #0x80; ret   (12 bytes)
        ("_getppid".to_string(), syscall_with_ret(SYS_GETPPID)),
        // _access: mov x16, #33; brk #0x80; ret   (12 bytes)
        ("_access".to_string(), syscall_with_ret(SYS_ACCESS)),
        // _ioctl: mov x16, #54; brk #0x80; ret   (12 bytes)
        ("_ioctl".to_string(), syscall_with_ret(SYS_IOCTL)),
        // _gettimeofday: mov x16, #116; brk #0x80; ret   (12 bytes)
        ("_gettimeofday".to_string(), syscall_with_ret(SYS_GETTIMEOFDAY)),
        // _time: mov x16, #131; brk #0x80; ret   (12 bytes)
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
        // _malloc: bump allocator simples   (56 bytes)
        (
            "_malloc".to_string(),
            vec![
                0x21, 0xc0, 0x85, 0xd2, 0x01, 0x00, 0xa0, 0xf2, 0x01, 0x02, 0xc0, 0xf2,
                0x22, 0x00, 0x40, 0xb9, 0x43, 0x00, 0x00, 0x0b, 0x63, 0x3c, 0x00, 0x11,
                0x63, 0x6c, 0x1c, 0x12, 0x04, 0x00, 0x9e, 0xd2, 0x04, 0x00, 0xa0, 0xf2,
                0x7f, 0x00, 0x04, 0x6b, 0x88, 0x00, 0x00, 0x54, 0x23, 0x00, 0x00, 0xb9,
                0xe0, 0x03, 0x02, 0x2a, 0xc0, 0x03, 0x5f, 0xd6,
            ],
        ),
        // _free: no-op   (4 bytes)
        (
            "_free".to_string(),
            vec![0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _printf: suporte básico a %s, %d, %u, %c, %%   (384 bytes)
        (
            "_printf".to_string(),
            vec![
                0xe3, 0x03, 0x00, 0xaa, 0x64, 0x14, 0x40, 0x38, 0x04, 0x03, 0x00, 0x34,
                0x9f, 0x94, 0x00, 0x71, 0xc1, 0x01, 0x00, 0x54, 0x64, 0x14, 0x40, 0x38,
                0x84, 0x02, 0x00, 0x34, 0x9f, 0xcc, 0x01, 0x71, 0x60, 0x02, 0x00, 0x54,
                0x9f, 0x90, 0x01, 0x71, 0xa0, 0x03, 0x00, 0x54, 0x9f, 0xd4, 0x01, 0x71,
                0xe0, 0x04, 0x00, 0x54, 0x9f, 0x8c, 0x01, 0x71, 0x00, 0x08, 0x00, 0x54,
                0x9f, 0x94, 0x00, 0x71, 0xe0, 0x08, 0x00, 0x54, 0xf0, 0xff, 0xff, 0x17,
                0xe4, 0x0f, 0x1f, 0x38, 0x90, 0x00, 0x80, 0xd2, 0x20, 0x00, 0x80, 0xd2,
                0xe1, 0x03, 0x00, 0x91, 0x22, 0x00, 0x80, 0xd2, 0x00, 0x10, 0x20, 0xd4,
                0xff, 0x43, 0x00, 0x91, 0xe8, 0xff, 0xff, 0x17, 0xc0, 0x03, 0x5f, 0xd6,
                0xe5, 0x03, 0x01, 0xaa, 0xa6, 0x14, 0x40, 0x38, 0x26, 0x01, 0x00, 0x34,
                0xe6, 0x0f, 0x1f, 0x38, 0x90, 0x00, 0x80, 0xd2, 0x20, 0x00, 0x80, 0xd2,
                0xe1, 0x03, 0x00, 0x91, 0x22, 0x00, 0x80, 0xd2, 0x00, 0x10, 0x20, 0xd4,
                0xff, 0x43, 0x00, 0x91, 0xf7, 0xff, 0xff, 0x17, 0xdb, 0xff, 0xff, 0x17,
                0xe5, 0x03, 0x01, 0xaa, 0xbf, 0x00, 0x00, 0xf1, 0x4a, 0x01, 0x00, 0x54,
                0xa6, 0x05, 0x80, 0x52, 0xe6, 0x0f, 0x1f, 0x38, 0x90, 0x00, 0x80, 0xd2,
                0x20, 0x00, 0x80, 0xd2, 0xe1, 0x03, 0x00, 0x91, 0x22, 0x00, 0x80, 0xd2,
                0x00, 0x10, 0x20, 0xd4, 0xff, 0x43, 0x00, 0x91, 0xe5, 0x03, 0x05, 0xcb,
                0x46, 0x01, 0x80, 0xd2, 0x07, 0x00, 0x80, 0xd2, 0xff, 0x83, 0x00, 0xd1,
                0xe8, 0x03, 0x00, 0x91, 0x05, 0x01, 0x00, 0xb4, 0xa9, 0x08, 0xc6, 0x9a,
                0x2a, 0x95, 0x06, 0x9b, 0x4a, 0xc1, 0x00, 0x91, 0x0a, 0x69, 0x27, 0x38,
                0xe7, 0x04, 0x00, 0x91, 0xe5, 0x03, 0x09, 0xaa, 0xf9, 0xff, 0xff, 0x17,
                0xa7, 0x01, 0x00, 0xb4, 0xe7, 0x04, 0x00, 0xd1, 0x06, 0x69, 0x67, 0x38,
                0xe6, 0x0f, 0x1f, 0x38, 0x90, 0x00, 0x80, 0xd2, 0x20, 0x00, 0x80, 0xd2,
                0xe1, 0x03, 0x00, 0x91, 0x22, 0x00, 0x80, 0xd2, 0x00, 0x10, 0x20, 0xd4,
                0xff, 0x43, 0x00, 0x91, 0x67, 0x00, 0x00, 0xb4, 0xe7, 0x04, 0x00, 0xd1,
                0xf6, 0xff, 0xff, 0x17, 0xff, 0x83, 0x00, 0x91, 0xb4, 0xff, 0xff, 0x17,
                0xe6, 0x03, 0x01, 0x2a, 0xe6, 0x0f, 0x1f, 0x38, 0x90, 0x00, 0x80, 0xd2,
                0x20, 0x00, 0x80, 0xd2, 0xe1, 0x03, 0x00, 0x91, 0x22, 0x00, 0x80, 0xd2,
                0x00, 0x10, 0x20, 0xd4, 0xff, 0x43, 0x00, 0x91, 0xab, 0xff, 0xff, 0x17,
                0xa6, 0x04, 0x80, 0x52, 0xe6, 0x0f, 0x1f, 0x38, 0x90, 0x00, 0x80, 0xd2,
                0x20, 0x00, 0x80, 0xd2, 0xe1, 0x03, 0x00, 0x91, 0x22, 0x00, 0x80, 0xd2,
                0x00, 0x10, 0x20, 0xd4, 0xff, 0x43, 0x00, 0x91, 0xa2, 0xff, 0xff, 0x17,
            ],
        ),
        // _strcmp: compara duas strings   (36 bytes)
        (
            "_strcmp".to_string(),
            vec![
                0x02, 0x00, 0x80, 0xd2, 0x03, 0x68, 0x62, 0x38, 0x24, 0x68, 0x62, 0x38,
                0xa3, 0x00, 0x00, 0x34, 0x63, 0x00, 0x04, 0x4b, 0x61, 0x00, 0x00, 0x54,
                0x42, 0x04, 0x00, 0x91, 0xfa, 0xff, 0xff, 0x17, 0x60, 0x00, 0x04, 0x4b,
            ],
        ),
        // _strlen: comprimento de string   (28 bytes)
        (
            "_strlen".to_string(),
            vec![
                0x01, 0x00, 0x80, 0xd2, 0x02, 0x68, 0x61, 0x38, 0x62, 0x00, 0x00, 0x34,
                0x21, 0x04, 0x00, 0x91, 0xfd, 0xff, 0xff, 0x17, 0xe0, 0x03, 0x01, 0xaa,
                0xc0, 0x03, 0x5f, 0xd6,
            ],
        ),
        // _strcpy: copia string   (28 bytes)
        (
            "_strcpy".to_string(),
            vec![
                0x02, 0x00, 0x80, 0xd2, 0x23, 0x68, 0x62, 0x38, 0x03, 0x68, 0x22, 0x38,
                0x63, 0x00, 0x00, 0x34, 0x42, 0x04, 0x00, 0x91, 0xfc, 0xff, 0xff, 0x17,
                0xc0, 0x03, 0x5f, 0xd6,
            ],
        ),
        // _strchr: busca caractere em string   (44 bytes)
        (
            "_strchr".to_string(),
            vec![
                0x02, 0x00, 0x80, 0xd2, 0x03, 0x68, 0x62, 0x38, 0xe3, 0x00, 0x00, 0x34,
                0x7f, 0x00, 0x01, 0x6b, 0x60, 0x00, 0x00, 0x54, 0x42, 0x04, 0x00, 0x91,
                0xfb, 0xff, 0xff, 0x17, 0x00, 0x00, 0x02, 0x8b, 0xc0, 0x03, 0x5f, 0xd6,
                0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6,
            ],
        ),
        // _memcpy: copia n bytes de src para dest   (32 bytes)
        (
            "_memcpy".to_string(),
            vec![
                0x03, 0x00, 0x80, 0xd2, 0xc2, 0x00, 0x00, 0xb4, 0x24, 0x68, 0x63, 0x38,
                0x04, 0x68, 0x23, 0x38, 0x63, 0x04, 0x00, 0x91, 0x42, 0x04, 0x00, 0xd1,
                0xfb, 0xff, 0xff, 0x17, 0xc0, 0x03, 0x5f, 0xd6,
            ],
        ),
        // _calloc: aloca nmemb*size bytes preenchidos com zero   (36 bytes)
        (
            "_calloc".to_string(),
            vec![
                0x02, 0x7c, 0x01, 0x9b, 0x43, 0xc0, 0x85, 0xd2, 0x03, 0x00, 0xa0, 0xf2,
                0x03, 0x02, 0xc0, 0xf2, 0x64, 0x00, 0x40, 0xb9, 0xe0, 0x03, 0x04, 0x2a,
                0x84, 0x00, 0x02, 0x0b, 0x64, 0x00, 0x00, 0xb9, 0xc0, 0x03, 0x5f, 0xd6,
            ],
        ),
        // _realloc: no-op, retorna o ponteiro original   (4 bytes)
        (
            "_realloc".to_string(),
            vec![0xc0, 0x03, 0x5f, 0xd6],
        ),
        // qsort: no-op (não ordena, mas não crasha)   (4 bytes)
        (
            "qsort".to_string(),
            vec![0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _mach_task_self_: retorna um port tarefa (valor fixo 1)   (8 bytes)
        (
            "_mach_task_self_".to_string(),
            vec![0x20, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _mach_port_deallocate: no-op, retorna KERN_SUCCESS (0)   (8 bytes)
        (
            "_mach_port_deallocate".to_string(),
            vec![0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _mach_vm_region: stub, retorna KERN_SUCCESS (0)   (8 bytes)
        (
            "_mach_vm_region".to_string(),
            vec![0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _sysctl: syscall BSD 192 (__sysctl)   (12 bytes)
        (
            "_sysctl".to_string(),
            vec![0x10, 0x18, 0x80, 0xd2, 0x00, 0x10, 0x20, 0xd4, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _kpersona_pidinfo: stub, retorna -1 (erro)   (8 bytes)
        (
            "_kpersona_pidinfo".to_string(),
            vec![0x00, 0x00, 0x80, 0x92, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // task_info: stub, retorna KERN_SUCCESS (0)   (8 bytes)
        (
            "task_info".to_string(),
            vec![0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // task_threads: stub, retorna KERN_SUCCESS (0)   (8 bytes)
        (
            "task_threads".to_string(),
            vec![0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // thread_info: stub, retorna KERN_SUCCESS (0)   (8 bytes)
        (
            "thread_info".to_string(),
            vec![0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _proc_pidinfo: stub, retorna -1 (erro)   (8 bytes)
        (
            "_proc_pidinfo".to_string(),
            vec![0x00, 0x00, 0x80, 0x92, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _task_read_for_pid: stub, retorna -1 (erro)   (8 bytes)
        (
            "_task_read_for_pid".to_string(),
            vec![0x00, 0x00, 0x80, 0x92, 0xc0, 0x03, 0x5f, 0xd6],
        ),
        // _vm_deallocate: stub, retorna KERN_SUCCESS (0)   (8 bytes)
        (
            "_vm_deallocate".to_string(),
            vec![0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6],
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
    // Aliases: variantes que reutilizam o stub principal. Em Darwin/Mac OS
    // os símbolos têm prefixo `_`; por exemplo `_fprintf` funciona como
    // `_printf` (escreve em stdout) e `_fputs` como `_puts`.
    let map: &[(&str, &str)] = &[
        ("_fprintf", "_printf"),
        ("_vfprintf", "_printf"),
        ("_vsprintf", "_printf"),
        ("_snprintf", "_printf"),
        ("_vsnprintf", "_printf"),
        ("_asprintf", "_printf"),
        ("_fputs", "_puts"),
        ("_puts", "_puts"),
        ("_putc", "_putchar"),
        ("_putchar", "_putchar"),
        ("_task_info", "task_info"),
        ("_task_threads", "task_threads"),
        ("_thread_info", "thread_info"),
    ];
    for (alias, target) in map {
        if let Some(&taddr) = out.iter().find(|(n, _)| n == target).map(|(_, a)| a) {
            if !out.iter().any(|(n, _)| n == alias) {
                out.push((alias.to_string(), taddr));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stub_addresses_are_contiguous() {
        let addrs = stub_addresses();
        // Verifica apenas os stubs principais (não aliases), que devem ser
        // contíguos a partir de STUB_BASE.
        let mut last = STUB_BASE;
        for (name, _) in stub_bytes() {
            let found = addrs
                .iter()
                .find(|(n, _)| n.as_str() == name.as_str())
                .expect("stub {name} não encontrado");
            assert_eq!(found.1, last, "stub {name} não está contíguo");
            let bytes = stub_bytes()
                .iter()
                .find(|(n, _)| n.as_str() == name.as_str())
                .unwrap()
                .1
                .clone();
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

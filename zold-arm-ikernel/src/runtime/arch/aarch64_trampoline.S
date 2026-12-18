// SPDX-License-Identifier: GPL-3.0-or-later

// Trampoline assembly para ARM64: host ↔ guest context switch
// Permite executar código guest nativo e interceptar syscalls via brk #0x80

.section .text
.global guest_enter
.global guest_exit_syscall
.global guest_save_host_regs
.global guest_restore_host_regs

// Estrutura de registradores (33 registradores: x0-x30, sp, pc, pstate)
.struct 0
REG_X0:    .quad 0
REG_X1:    .quad 0
REG_X2:    .quad 0
REG_X3:    .quad 0
REG_X4:    .quad 0
REG_X5:    .quad 0
REG_X6:    .quad 0
REG_X7:    .quad 0
REG_X8:    .quad 0
REG_X9:    .quad 0
REG_X10:   .quad 0
REG_X11:   .quad 0
REG_X12:   .quad 0
REG_X13:   .quad 0
REG_X14:   .quad 0
REG_X15:   .quad 0
REG_X16:   .quad 0
REG_X17:   .quad 0
REG_X18:   .quad 0
REG_X19:   .quad 0
REG_X20:   .quad 0
REG_X21:   .quad 0
REG_X22:   .quad 0
REG_X23:   .quad 0
REG_X24:   .quad 0
REG_X25:   .quad 0
REG_X26:   .quad 0
REG_X27:   .quad 0
REG_X28:   .quad 0
REG_X29:   .quad 0  // FP
REG_X30:   .quad 0  // LR
REG_SP:    .quad 0
REG_PC:    .quad 0
REG_PSTATE: .quad 0
REGS_SIZE = .

// Variáveis globais para contextos
.section .bss
.global host_context
.global guest_context
host_context: .skip REGS_SIZE
guest_context: .skip REGS_SIZE

// Macro para salvar 31 registradores + sp
.macro SAVE_REGS base
    stp x0, x1, [\base, #REG_X0]
    stp x2, x3, [\base, #REG_X2]
    stp x4, x5, [\base, #REG_X4]
    stp x6, x7, [\base, #REG_X6]
    stp x8, x9, [\base, #REG_X8]
    stp x10, x11, [\base, #REG_X10]
    stp x12, x13, [\base, #REG_X12]
    stp x14, x15, [\base, #REG_X14]
    stp x16, x17, [\base, #REG_X16]
    stp x18, x19, [\base, #REG_X18]
    stp x20, x21, [\base, #REG_X20]
    stp x22, x23, [\base, #REG_X22]
    stp x24, x25, [\base, #REG_X24]
    stp x26, x27, [\base, #REG_X26]
    stp x28, x29, [\base, #REG_X28]
    str x30, [\base, #REG_X30]
    str sp, [\base, #REG_SP]
.endm

// Macro para restaurar 31 registradores + sp
.macro LOAD_REGS base
    ldp x0, x1, [\base, #REG_X0]
    ldp x2, x3, [\base, #REG_X2]
    ldp x4, x5, [\base, #REG_X4]
    ldp x6, x7, [\base, #REG_X6]
    ldp x8, x9, [\base, #REG_X8]
    ldp x10, x11, [\base, #REG_X10]
    ldp x12, x13, [\base, #REG_X12]
    ldp x14, x15, [\base, #REG_X14]
    ldp x16, x17, [\base, #REG_X16]
    ldp x18, x19, [\base, #REG_X18]
    ldp x20, x21, [\base, #REG_X20]
    ldp x22, x23, [\base, #REG_X22]
    ldp x24, x25, [\base, #REG_X24]
    ldp x26, x27, [\base, #REG_X26]
    ldp x28, x29, [\base, #REG_X28]
    ldr x30, [\base, #REG_X30]
    ldr sp, [\base, #REG_SP]
.endm

// ============================================================
// guest_enter: salva host, carrega guest, salta para guest
// Retorna quando guest executa brk #0x80 (SIGTRAP handler restaura host)
// x0 = &guest_regs, x1 = &host_regs
// Retorna: x0 = 0 (syscall), x0 = 1 (exit), x0 = -1 (erro)
// ============================================================
guest_enter:
    // Salvar registradores host
    SAVE_REGS x1
    
    // Salvar PC (próxima instrução após chamada) e PSTATE
    adr x2, 1f
    str x2, [x1, #REG_PC]
    mrs x2, spsr_el1
    str x2, [x1, #REG_PSTATE]
1:
    
    // Carregar registradores guest
    LOAD_REGS x0
    
    // Carregar PC guest e saltar
    ldr x2, [x0, #REG_PC]
    br x2
    
    // ===== RETORNA AQUI APÓS SIGTRAP HANDLER RESTAURAR HOST =====
    // Se chegamos aqui, o signal handler restaurou os registradores host
    // e retornou. Agora x0-x30, sp são os do host.
    // Verificar se guest quer syscall (x8 = número syscall ARM64)
    // Convenção: guest coloca syscall number em x8 antes de brk #0x80
    
    // Retornar para Rust: x0 = 0 indica syscall pendente
    mov x0, #0
    ret

// ============================================================
// guest_exit_syscall: salva guest, restaura host, salta para host PC
// x0 = &guest_regs, x1 = &host_regs
// ============================================================
guest_exit_syscall:
    // Salvar registradores guest atuais
    SAVE_REGS x0
    str x0, [x0, #REG_PC]   // PC atual (depois do brk)
    mrs x2, spsr_el1
    str x2, [x0, #REG_PSTATE]
    
    // Restaurar registradores host
    LOAD_REGS x1
    
    // Restaurar PC host e saltar
    ldr x2, [x1, #REG_PC]
    br x2

// ============================================================
// Funções auxiliares para uso direto do Rust
// ============================================================

// Salva registradores host no buffer
// void guest_save_host_regs(void* host_ctx);
guest_save_host_regs:
    SAVE_REGS x0
    adr x1, 1f
    str x1, [x0, #REG_PC]
    mrs x1, spsr_el1
    str x1, [x0, #REG_PSTATE]
1:
    ret

// Restaura registradores host do buffer
// void guest_restore_host_regs(void* host_ctx);
guest_restore_host_regs:
    LOAD_REGS x0
    ldr x1, [x0, #REG_PC]
    br x1
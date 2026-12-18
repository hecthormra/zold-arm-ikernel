// SPDX-License-Identifier: GPL-3.0-or-later

// Trampoline assembly para ARM64: host ↔ guest context switch
// Permite executar código guest nativo e interceptar syscalls via brk #0x80

.section .text
.global guest_enter
.global guest_exit_syscall
.global guest_save_host_regs
.global guest_restore_host_regs

// Offsets no RegContext (33 registradores * 8 bytes = 264 bytes)
// x0-x30: 0-240, sp: 248, pc: 256, pstate: 264
#define REG_X0    0
#define REG_X1    8
#define REG_X2    16
#define REG_X3    24
#define REG_X4    32
#define REG_X5    40
#define REG_X6    48
#define REG_X7    56
#define REG_X8    64
#define REG_X9    72
#define REG_X10   80
#define REG_X11   88
#define REG_X12   96
#define REG_X13   104
#define REG_X14   112
#define REG_X15   120
#define REG_X16   128
#define REG_X17   136
#define REG_X18   144
#define REG_X19   152
#define REG_X20   160
#define REG_X21   168
#define REG_X22   176
#define REG_X23   184
#define REG_X24   192
#define REG_X25   200
#define REG_X26   208
#define REG_X27   216
#define REG_X28   224
#define REG_X29   232
#define REG_X30   240
#define REG_SP    248
#define REG_PC    256
#define REG_PSTATE 264
#define REGS_SIZE 272

// Variáveis globais para contextos (em .data para permitir acesso)
.section .data
.global host_context
.global guest_context
host_context: .skip REGS_SIZE
guest_context: .skip REGS_SIZE

// Macro para salvar 31 registradores + sp
// x0-x30 via STP/STR (offsets 0-240), sp via MOV+STR (offset 248)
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
    // sp: mover para x16, depois store (sp não pode ser operand de STR)
    mov x16, sp
    add x17, \base, #REG_SP
    str x16, [x17]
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
    // sp: load para x16, depois MOV para sp
    add x16, \base, #REG_SP
    ldr x16, [x16]
    mov sp, x16
.endm

// Helper para store PC e PSTATE (offsets 256, 264 > 255)
.macro STR_PC_PSTATE reg_pc, reg_pstate, base
    add x16, \base, #REG_PC
    str \reg_pc, [x16]
    add x16, \base, #REG_PSTATE
    str \reg_pstate, [x16]
.endm

// Helper para load PC (offset 256 > 255)
.macro LDR_PC base, reg_dest
    add x16, \base, #REG_PC
    ldr \reg_dest, [x16]
.endm

// Helper para store/load com offset > 255 (PC, PSTATE)
.macro STR_OFFSET reg, base, offset
    add x16, \base, #\offset
    str \reg, [x16]
.endm

.macro LDR_OFFSET reg, base, offset
    add x16, \base, #\offset
    ldr \reg, [x16]
.endm

// ============================================================
// guest_enter: salva host, carrega guest, salta para guest
// Retorna quando guest executa brk #0x80 (SIGTRAP handler restaura host)
// x0 = &guest_regs, x1 = &host_regs
// Retorna: x0 = 0 (syscall), x0 = 1 (exit), x0 = -1 (erro)
// ============================================================
guest_enter:
    // Salvar registradores host (x1 = host_ctx)
    SAVE_REGS x1
    
    // Salvar PC de retorno (label 2) e PSTATE no host_ctx
    adr x2, 2f
    mrs x3, spsr_el1
    STR_PC_PSTATE x2, x3, x1
    
1:  // Ponto de entrada do guest
    mov x17, x0           // Salvar ponteiro guest_ctx (x17 = scratch IP0)
    LOAD_REGS x0          // Carregar registradores guest (clobber x0-x30, sp)
    LDR_OFFSET x2, x17, REG_PC  // Carregar PC guest do ponteiro salvo
    br x2                 // Saltar para PC guest
    
2:  // Retorna aqui após SIGTRAP handler restaurar registradores host
    mov x0, #0            // Retornar 0 = syscall pendente
    ret

// ============================================================
// guest_exit_syscall: salva guest, restaura host, salta para host PC
// x0 = &guest_regs, x1 = &host_regs
// ============================================================
guest_exit_syscall:
    // Salvar registradores guest atuais (x0 = guest_ctx)
    SAVE_REGS x0
    // PC atual (depois do brk #0x80)
    adr x2, 2f
    mrs x3, spsr_el1
    STR_PC_PSTATE x2, x3, x0
2:
    mov x17, x1           // Salvar ponteiro host_ctx
    LOAD_REGS x1          // Restaurar registradores host
    LDR_OFFSET x2, x17, REG_PC  // Carregar PC host
    br x2                 // Saltar para host PC

// ============================================================
// Funções auxiliares para uso direto do Rust
// ============================================================

// Salva registradores host no buffer
// void guest_save_host_regs(void* host_ctx);
guest_save_host_regs:
    SAVE_REGS x0              // x0 = host_ctx
    adr x1, 1f
    mrs x2, spsr_el1
    STR_PC_PSTATE x1, x2, x0
1:
    ret

// Restaura registradores host do buffer
// void guest_restore_host_regs(void* host_ctx);
guest_restore_host_regs:
    mov x17, x0               // Salvar ponteiro host_ctx
    LOAD_REGS x0              // Restaurar registradores host
    LDR_OFFSET x1, x17, REG_PC  // Carregar PC host
    br x1                     // Saltar para host PC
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

// Variáveis globais para contextos (em .data)
.section .data
.align 3
.global host_context
.global guest_context
host_context: .skip REGS_SIZE
guest_context: .skip REGS_SIZE

// Variáveis temporárias para salvar ponteiros que sobrevivem a LOAD_REGS
.align 3
.global guest_ctx_save
.global host_ctx_save
guest_ctx_save: .skip 8
host_ctx_save: .skip 8

// Volta para .text: tudo abaixo (macros e funcoes) e codigo executavel.
// Sem isto, guest_enter caia em .data (nao executavel) e dava SIGSEGV.
.text

// Macro para salvar 31 registradores + sp
// base = registro contendo ponteiro para RegContext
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
    mov x16, sp
    add x17, \base, #REG_SP
    str x16, [x17]
.endm

// Macro para restaurar 31 registradores + sp
// base = registro contendo ponteiro para RegContext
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
    add x16, \base, #REG_SP
    ldr x16, [x16]
    mov sp, x16
.endm

// Restaura x0-x30 e sp do RegContext apontado por x17 e salta para o PC salvo.
// x17 e a base e por isso e lido POR ULTIMO (LOAD_REGS carregava o proprio registrador-base
// no meio da sequencia, e os ldp seguintes usavam o valor do guest como endereco -> SIGSEGV).
// x16 e usado como temporario e alvo do salto: o x16 do guest nao e restaurado.
// O PSTATE (NZCV, inclusive o CARRY bit 29 usado para errno Darwin) é restaurado.
.macro LOAD_REGS_JUMP
    ldp x0, x1, [x17, #REG_X0]
    ldp x2, x3, [x17, #REG_X2]
    ldp x4, x5, [x17, #REG_X4]
    ldp x6, x7, [x17, #REG_X6]
    ldp x8, x9, [x17, #REG_X8]
    ldp x10, x11, [x17, #REG_X10]
    ldp x12, x13, [x17, #REG_X12]
    ldp x14, x15, [x17, #REG_X14]
    ldp x18, x19, [x17, #REG_X18]
    ldp x20, x21, [x17, #REG_X20]
    ldp x22, x23, [x17, #REG_X22]
    ldp x24, x25, [x17, #REG_X24]
    ldp x26, x27, [x17, #REG_X26]
    ldp x28, x29, [x17, #REG_X28]
    ldr x30, [x17, #REG_X30]
    ldr x16, [x17, #REG_SP]
    mov sp, x16
    ldr x16, [x17, #REG_PSTATE]
    msr nzcv, x16
    ldr x16, [x17, #REG_PC]
    ldr x17, [x17, #REG_X17]
    br x16
.endm

// Helper para load/store com variável global (usa adrp para PIC)
.macro ADRP_GLOBAL reg, symbol
    adrp \reg, \symbol
    add \reg, \reg, :lo12:\symbol
.endm

// Helper para load PC de um RegContext (offset 256 > 255 para imm)
// base = registro com ponteiro para RegContext
.macro LDR_PC_FROM_CTX reg_dest, reg_ctx
    add x16, \reg_ctx, #REG_PC
    ldr \reg_dest, [x16]
.endm

// ============================================================
// guest_enter: salva host, carrega guest, salta para guest
// x0 = &guest_regs, x1 = &host_regs
// Retorna: x0 = 0 (syscall pendente)
// ============================================================
guest_enter:
    // Salvar registradores host (x1 = host_ctx)
    SAVE_REGS x1

    // Salvar PC de retorno (label 2) e PSTATE no host_ctx (x1 = ponteiro)
    adr x2, 2f
    mrs x3, nzcv
    str x2, [x1, #REG_PC]
    str x3, [x1, #REG_PSTATE]

1:  // Ponto de entrada do guest: carrega o contexto de x0 e salta para o PC guest
    mov x17, x0
    LOAD_REGS_JUMP

2:  // Retorna aqui após SIGTRAP handler modificar ucontext e retornar
    mov x0, #0            // Retornar 0 = syscall pendente
    ret

// ============================================================
// guest_exit_syscall: salva host, carrega guest, salta para guest
// x0 = &guest_regs, x1 = &host_regs
// Não retorna (salta para guest PC).
// ============================================================
guest_exit_syscall:
    // Salvar registradores host atuais no host_ctx (x1)
    SAVE_REGS x1

    mov x17, x0
    LOAD_REGS_JUMP

// ============================================================
// Funções auxiliares para uso direto do Rust
// ============================================================

// Salva registradores host no buffer
// void guest_save_host_regs(void* host_ctx);
guest_save_host_regs:
    SAVE_REGS x0              // x0 = host_ctx
    adr x1, 1f
    mrs x2, nzcv
    str x1, [x0, #REG_PC]
    str x2, [x0, #REG_PSTATE]
1:
    ret

// Restaura registradores host do buffer
// void guest_restore_host_regs(void* host_ctx);
// Não retorna (salta para host PC salvo no contexto).
guest_restore_host_regs:
    mov x17, x0
    LOAD_REGS_JUMP

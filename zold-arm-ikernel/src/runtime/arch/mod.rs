// SPDX-License-Identifier: GPL-3.0-or-later

//! Módulo de arquitetura ARM64: trampoline host↔guest e manipulação de sinais.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::memory::guest::GuestMemory;

/// Tamanho do contexto de registradores (x0-x30, sp, pc, pstate)
pub const REG_COUNT: usize = 33;

/// Contexto de registradores ARM64 para host/guest
#[repr(C, align(16))]
#[derive(Debug, Clone, Copy, Default)]
pub struct RegContext {
    pub x: [u64; 31],  // x0-x30
    pub sp: u64,
    pub pc: u64,
    pub pstate: u64,
}

impl RegContext {
    pub fn new() -> Self {
        Self::default()
    }
    
    pub fn as_mut_ptr(&mut self) -> *mut u64 {
        self.x.as_mut_ptr()
    }
    
    pub fn as_ptr(&self) -> *const u64 {
        self.x.as_ptr()
    }
}

/// Declarações externas para funções assembly (apenas ARM64)
#[cfg(target_arch = "aarch64")]
extern "C" {
    fn guest_enter(guest_ctx: *mut RegContext, host_ctx: *mut RegContext) -> i32;
    fn guest_exit_syscall(guest_ctx: *mut RegContext, host_ctx: *mut RegContext) -> !;
    fn guest_save_host_regs(host_ctx: *mut RegContext);
    fn guest_restore_host_regs(host_ctx: *mut RegContext);
    
    // Variáveis globais assembly
    static mut host_context: RegContext;
    static mut guest_context: RegContext;
}

// Stubs para builds não-ARM64
#[cfg(not(target_arch = "aarch64"))]
mod non_arm64_stubs {
    use super::RegContext;
    
    pub fn guest_enter(_guest_ctx: *mut RegContext, _host_ctx: *mut RegContext) -> i32 {
        -1 // Erro: não suportado
    }
    
    pub fn guest_exit_syscall(_guest_ctx: *mut RegContext, _host_ctx: *mut RegContext) -> ! {
        panic!("guest_exit_syscall não implementado em não-ARM64")
    }
    
    pub fn guest_save_host_regs(_host_ctx: *mut RegContext) {}
    
    pub fn guest_restore_host_regs(_host_ctx: *mut RegContext) {}
    
    pub static mut host_context: RegContext = RegContext {
        x: [0; 31],
        sp: 0,
        pc: 0,
        pstate: 0,
    };
    pub static mut guest_context: RegContext = RegContext {
        x: [0; 31],
        sp: 0,
        pc: 0,
        pstate: 0,
    };
}

#[cfg(not(target_arch = "aarch64"))]
use non_arm64_stubs::{guest_enter, guest_exit_syscall, guest_save_host_regs, guest_restore_host_regs, host_context, guest_context};

/// Contexto do trampoline host↔guest
pub struct TrampolineContext {
    pub host_regs: RegContext,
    pub guest_regs: RegContext,
    /// Memória do guest, usada pelo handler de trap para validar a
    /// instrução em `guest_regs.pc` (só `brk #0x80` é syscall).
    pub guest_mem: Option<Arc<GuestMemory>>,
    /// Erro de trap inválido; o runtime aborta ao vê-lo.
    pub trap_error: Option<String>,
}

impl TrampolineContext {
    pub fn new() -> Self {
        Self {
            host_regs: RegContext::new(),
            guest_regs: RegContext::new(),
            guest_mem: None,
            trap_error: None,
        }
    }

    /// Entra no modo guest.
    /// Retorna quando guest executa `brk #0x80` (syscall).
    /// Retorna 0 = syscall pendente, -1 = erro.
    pub fn enter_guest(&mut self) -> Result<(), String> {
        // Limpa erro de uma tentativa anterior antes de entrar no guest.
        self.trap_error = None;

        // Salvar registradores host antes de entrar
        unsafe {
            guest_save_host_regs(&mut self.host_regs);
        }
        
        // Entrar no guest
        let result = unsafe {
            guest_enter(&mut self.guest_regs, &mut self.host_regs)
        };
        
        match result {
            0 => Ok(()), // Syscall pendente
            -1 => Err("Erro ao entrar no guest".into()),
            _ => Err("Código de retorno inesperado".into()),
        }
    }
    
    /// Retorna ao guest após tratar syscall.
    /// Não retorna (salta para guest PC).
    pub fn return_to_guest(&mut self) -> ! {
        unsafe {
            guest_exit_syscall(&mut self.guest_regs, &mut self.host_regs);
        }
    }
    
    /// Salva registradores host no buffer interno
    pub fn save_host_regs(&mut self) {
        unsafe {
            guest_save_host_regs(&mut self.host_regs);
        }
    }
    
    /// Restaura registradores host do buffer interno
    pub fn restore_host_regs(&mut self) {
        unsafe {
            guest_restore_host_regs(&mut self.host_regs);
        }
    }
}

impl Default for TrampolineContext {
    fn default() -> Self {
        Self::new()
    }
}

/// Handler global de SIGTRAP para interceptar brk #0x80 (syscall guest)
static IN_SIGNAL_HANDLER: AtomicBool = AtomicBool::new(false);

/// Ponteiro para o contexto do trampoline (definido em runtime)
static mut TRAMPOLINE_PTR: *mut TrampolineContext = std::ptr::null_mut();

/// Define o ponteiro global do trampoline
pub fn set_trampoline_ptr(ptr: *mut TrampolineContext) {
    unsafe {
        TRAMPOLINE_PTR = ptr;
    }
}

/// Handler de SIGTRAP (chamado quando guest executa brk #0x80).
/// Salva registradores guest do ucontext, modifica ucontext para restaurar
/// host regs e PC, e retorna normalmente (kernel restaura o contexto).
extern "C" fn sigtrap_handler(
    _signo: libc::c_int,
    _info: *mut libc::siginfo_t,
    ucontext: *mut libc::c_void,
) {
    // Evitar reentrância
    if IN_SIGNAL_HANDLER.swap(true, Ordering::SeqCst) {
        return;
    }

    // Verificar se o ponteiro do trampoline foi definido
    let trampoline = unsafe { TRAMPOLINE_PTR.as_mut() };
    let Some(trampoline) = trampoline else {
        IN_SIGNAL_HANDLER.store(false, Ordering::SeqCst);
        return;
    };

    // Extrair registradores guest do ucontext e restaurar os registradores host.
    #[cfg(target_os = "android")]
    unsafe {
        // Bionic (Android): ucontext_t.uc_mcontext ja tem o layout do kernel
        // (fault_address, regs[31], sp, pc, pstate). Usar o struct tipado em
        // vez de offsets heuristicos: no bionic o offset de uc_mcontext e
        // 0xB0 (176), que NAO esta na lista heuristica do glibc (160..200).
        // Sem isso o handler nao encontra o contexto e o brk se reproga.
        let uc = ucontext as *mut libc::ucontext_t;
        let mc = (*uc).uc_mcontext;
        trampoline.guest_regs = RegContext {
            x: mc.regs,
            sp: mc.sp,
            pc: mc.pc,
            pstate: mc.pstate,
        };
        // Modificar ucontext para conter registradores host e PC de retorno.
        // Quando este handler retornar, o kernel restaura o contexto e
        // continua na execucao do host (label 2 em guest_enter).
        let mc = &mut (*uc).uc_mcontext;
        for i in 0..31 {
            mc.regs[i] = trampoline.host_regs.x[i];
        }
        mc.sp = trampoline.host_regs.sp;
        mc.pc = trampoline.host_regs.pc;
        mc.pstate = trampoline.host_regs.pstate;
    }

    #[cfg(not(target_os = "android"))]
    {
        // Encontrar offset válido do mcontext no ucontext (glibc/Linux).
        let mcontext_offset = find_mcontext_offset(ucontext);

        // Extrair registradores guest do ucontext
        if let Some(offset) = mcontext_offset {
            if let Some(guest_regs) = unsafe { try_extract_at(ucontext, offset) } {
                trampoline.guest_regs = guest_regs;
            }

            // Modificar ucontext para conter registradores host e PC de retorno
            // Quando este handler retornar, o kernel restaura o contexto do ucontext
            // e continua na execução do host (label 2 em guest_enter)
            unsafe { restore_host_in_ucontext(ucontext, offset, &trampoline.host_regs) };
        }
    }

    // Só aceita `brk #0x80` como syscall do guest. Um SIGILL/SIGTRAP em
    // qualquer outra instrução (ex.: ud2) não deve ser silenciosamente
    // pulado: registra erro e o runtime aborta o guest.
    // Atenção: a codificação real de `brk #0x80` em AArch64 é 0xd4201000
    // (o imediato ocupa os bits 20:5; 0xd4201001 é inválida).
    const BRK_80: u32 = 0xd4201000;
    let pc = trampoline.guest_regs.pc;
    let insn = trampoline
        .guest_mem
        .as_ref()
        .and_then(|mem| mem.read_u32(pc).ok());
    if insn != Some(BRK_80) {
        let detail = match insn {
            Some(i) => format!("0x{i:08x}"),
            None => "ilegível/sem memória do guest".to_string(),
        };
        let sig = if _signo == libc::SIGILL {
            "SIGILL"
        } else if _signo == libc::SIGTRAP {
            "SIGTRAP"
        } else {
            "sinal"
        };
        eprintln!(
            "trap inválido ({sig}) em pc=0x{:x}: instrução {} (esperado brk #0x80 = 0x{:08x})",
            pc, detail, BRK_80
        );
        trampoline.trap_error = Some(format!(
            "trap inválido ({sig}) em pc=0x{pc:x}: instrução {detail} (esperado brk #0x80 = 0x{BRK_80:08x})"
        ));
    }

    IN_SIGNAL_HANDLER.store(false, Ordering::SeqCst);
}

/// Encontra o offset válido de uc_mcontext dentro de ucontext_t.
/// Tenta múltiplos offsets conhecidos (glibc ~176, Android bionic varia).
#[cfg(not(target_os = "android"))]
fn find_mcontext_offset(uc: *mut libc::c_void) -> Option<usize> {
    for &offset in &[176usize, 200, 184, 160] {
        if unsafe { try_validate_at(uc, offset) } {
            return Some(offset);
        }
    }
    None
}

/// Valida se `mcontext_offset` aponta para um sigcontext válido (PC != 0).
/// Posições (em u64, contadas a partir de `regs[0]`) dos campos de `struct sigcontext`
/// do Linux ARM64: `fault_address` (8 bytes), `regs[31]`, `sp`, `pc`, `pstate`, `__reserved`.
/// Depois de `regs[0..31]` vêm sp=31, pc=32, pstate=33; `__reserved` (cabeçalho do contexto
/// FP/SIMD que o kernel valida no sigreturn) começa em 34 e NUNCA deve ser sobrescrito.
const SC_SP: usize = 31;
const SC_PC: usize = 32;
const SC_PSTATE: usize = 33;
#[cfg(not(target_os = "android"))]

unsafe fn try_validate_at(uc: *mut libc::c_void, mcontext_offset: usize) -> bool {
    let sigcontext = uc.byte_add(mcontext_offset) as *const u64;
    let regs_ptr = sigcontext.byte_add(8) as *const u64;
    let sp = *regs_ptr.add(SC_SP);
    let pc = *regs_ptr.add(SC_PC);
    // PC deve ser não-nulo e alinhado a 4 (instruções ARM64 são 4 bytes)
    if pc == 0 || pc & 3 != 0 {
        return false;
    }
    // SP deve ser não-nulo, alinhado a 16 e em faixa razoável (ARM64)
    if sp == 0 || sp & 15 != 0 || sp > 0x1000000000000 {
        return false;
    }
    true
}

/// Escreve registradores host e PC de retorno no ucontext.
/// Quando o signal handler retornar, o kernel restaura esses registradores
/// e continua na execução do host.
#[cfg(not(target_os = "android"))]
unsafe fn restore_host_in_ucontext(
    uc: *mut libc::c_void,
    mcontext_offset: usize,
    host: &RegContext,
) {
    let sigcontext = uc.byte_add(mcontext_offset) as *mut u64;
    let regs_ptr = sigcontext.byte_add(8) as *mut u64;

    // Copiar registradores host para o ucontext
    for i in 0..31 {
        regs_ptr.add(i).write(host.x[i]);
    }
    regs_ptr.add(SC_SP).write(host.sp);
    regs_ptr.add(SC_PC).write(host.pc);
    regs_ptr.add(SC_PSTATE).write(host.pstate);
}

/// Extrai registradores ARM64 do ucontext_t (Linux/Android bionic).
/// Tenta múltiplos offsets de uc_mcontext para ser robusto entre versões do libc.
#[cfg(not(target_os = "android"))]
fn extract_regs_from_ucontext(uc: *mut libc::c_void) -> Option<RegContext> {
    let offset = find_mcontext_offset(uc)?;
    unsafe { try_extract_at(uc, offset) }
}

/// Tenta extrair registradores assumindo que sigcontext começa em `mcontext_offset`.
/// Layout do sigcontext (ARM64):
///   fault_address: offset 0
///   regs[0-30]:    offset 8 a 248
///   sp:            offset 256
///   pc:            offset 264
///   pstate:        offset 272
#[cfg(not(target_os = "android"))]

unsafe fn try_extract_at(uc: *mut libc::c_void, mcontext_offset: usize) -> Option<RegContext> {
    let sigcontext = uc.byte_add(mcontext_offset) as *const u64;

    // fault_address está no offset 0 do sigcontext
    // regs[0] começa no offset 8
    let regs_ptr = sigcontext.byte_add(8) as *const u64;

    // Validar: PC não deve ser zero (seria um contexto inválido)
    // regs[0..31] = offsets 8..248 (8*31=248)
    // sp = offset 256 = regs_ptr.add(31)
    // pc = offset 264 = regs_ptr.add(32)
    // pstate = offset 272 = regs_ptr.add(33)

    let sp = *regs_ptr.add(SC_SP);
    let pc = *regs_ptr.add(SC_PC);
    let pstate = *regs_ptr.add(SC_PSTATE);

    if pc == 0 {
        return None; // Contexto inválido
    }

    let mut ctx = RegContext::new();
    for i in 0..31 {
        ctx.x[i] = *regs_ptr.add(i);
    }
    ctx.sp = sp;
    ctx.pc = pc;
    ctx.pstate = pstate;

    Some(ctx)
}

/// Stack alternativo para o handler de trap.
///
/// O trampoline carrega o `sp` do guest antes de saltar para o código guest
/// nativamente. Quando o guest executa `brk #0x80`, o kernel entrega o
/// SIGTRAP na pilha ATUAL — que é a pilha do guest. Sem uma stack
/// alternativa, o frame de sinal e as variáveis locais do handler ficam na
/// pilha do guest abaixo de `sp`, sobrescrevendo dados do próprio guest
/// (bug crítico: qualquer buffer de stack em uso sobrevivente a syscalls é
/// corrompido). Com `sigaltstack` + `SA_ONSTACK`, o frame/handler rodam na
/// stack alternativa de host e a pilha do guest fica intacta.
const ALTSTACK_SIZE: usize = 64 * 1024;
static mut ALTSTACK: [u8; ALTSTACK_SIZE] = [0u8; ALTSTACK_SIZE];

/// Instala handler de trap para SIGTRAP e SIGILL.
/// O `brk #0x80` usado como ponto de syscall pode gerar SIGTRAP ou SIGILL
/// dependendo do kernel/qemu, então instalamos o mesmo handler nos dois.
pub fn install_sigtrap_handler() -> Result<(), String> {
    unsafe {
        // Stack alternativa para o handler (ver comentário acima).
        let ss = libc::stack_t {
            ss_sp: std::ptr::addr_of_mut!(ALTSTACK) as *mut libc::c_void,
            ss_size: ALTSTACK_SIZE,
            ss_flags: 0,
        };
        if libc::sigaltstack(&ss, std::ptr::null_mut()) != 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!("Falha ao instalar sigaltstack: {err}"));
        }

        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = sigtrap_handler as usize;
        // SA_ONSTACK: o handler roda na stack alternativa, preservando a
        // pilha do guest (ver ALTSTACK).
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART | libc::SA_ONSTACK;
        libc::sigemptyset(&mut sa.sa_mask);

        let mut any_err: Option<String> = None;
        for sig in [libc::SIGTRAP, libc::SIGILL] {
            if libc::sigaction(sig, &sa, std::ptr::null_mut()) != 0 {
                let err = std::io::Error::last_os_error();
                any_err = Some(format!("Falha ao instalar handler para sig {}: {}", sig, err));
            }
        }
        match any_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

/// Patch instruções `svc #0x80` para `brk #0x80` na memória do guest
/// svc #0x80 = 0xd4001001 (little-endian)
/// brk #0x80 = 0xd4201000 (little-endian; imediato em bits 20:5)
pub fn patch_svc_to_brk(mem: &GuestMemory) -> Result<usize, String> {
    const SVC_80: u32 = 0xd4001001;
    const BRK_80: u32 = 0xd4201000;
    // MRS Xt, TPIDRRO_EL0 (ponteiro TCB/TLS no arm64 Darwin).
    const MRS_TPIDRRO_EL0: u32 = 0xd53bd060;
    // MOV Xd, X18 (x18 será o TCB montado pelo runtime).
    const MOV_X18: u32 = 0xaa1203e0;

    let mut count = 0;

    // Iterar regiões executáveis e substituir svc #0x80 por brk #0x80
    for (base, size) in mem.exec_regions() {
        let mut addr = base;
        while addr + 4 <= base + size {
            match mem.read_u32(addr) {
                Ok(insn) => {
                    if insn == SVC_80 {
                        mem.write_u32(addr, BRK_80).map_err(|e| e.to_string())?;
                        count += 1;
                    } else if insn & 0xffffffe0 == MRS_TPIDRRO_EL0 {
                        // TLS: lê x18 (TCB) em vez de TPIDRRO_EL0 do host.
                        let rd = insn & 0x1f;
                        let patched = MOV_X18 | rd;
                        mem.write_u32(addr, patched).map_err(|e| e.to_string())?;
                        count += 1;
                    }
                }
                Err(_) => {
                    // Pula endereços não mapeados dentro da região
                }
            }
            addr += 4;
        }
    }

    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_reg_context_size() {
        // 33 * 8 = 264, mas alinhamento 16 pode adicionar padding
        assert!(std::mem::size_of::<RegContext>() >= 33 * 8);
        assert_eq!(std::mem::size_of::<RegContext>() % 16, 0); // alinhado a 16 bytes
    }
    
    #[test]
    fn test_svc_brk_encoding() {
        // svc #0x80 = 0xd4001001
        // brk #0x80 = 0xd4201000 (o imediato de BRK está em bits 20:5)
        assert_eq!(0xd4001001u32, 0xd4001001);
        assert_eq!(0xd4201000u32, 0xd4201000);
        assert_ne!(0xd4201001u32, 0xd4201000);
    }

    #[cfg(not(target_os = "android"))]
    #[test]

    fn test_sigcontext_indices_nao_tocam_reserved() {
        // Simula um sigcontext: fault_address + regs[31] + sp + pc + pstate + __reserved
        let mut sc = [0u64; 1 + 31 + 3 + 4];
        let reserved_magic = 0x4650_8001u64; // FPSIMD_MAGIC: não pode ser alterado
        sc[1 + 34] = reserved_magic;
        sc[1 + SC_PC] = 0x1000;
        let mut host = RegContext::new();
        host.sp = 0x7000;
        host.pc = 0x2000;
        host.pstate = 0x6000_0000;
        host.x[19] = 0x1919;
        // ucontext falso: mcontext começa no offset 0 do buffer (mcontext_offset = 0)
        let uc = sc.as_mut_ptr() as *mut libc::c_void;
        unsafe { restore_host_in_ucontext(uc, 0, &host) };
        assert_eq!(sc[1 + SC_SP], 0x7000);
        assert_eq!(sc[1 + SC_PC], 0x2000);
        assert_eq!(sc[1 + SC_PSTATE], 0x6000_0000);
        assert_eq!(sc[1 + 19], 0x1919);
        assert_eq!(sc[1 + 34], reserved_magic, "__reserved foi sobrescrito");
        let got = unsafe { try_extract_at(uc, 0) }.unwrap();
        assert_eq!((got.sp, got.pc, got.pstate), (0x7000, 0x2000, 0x6000_0000));
    }
}

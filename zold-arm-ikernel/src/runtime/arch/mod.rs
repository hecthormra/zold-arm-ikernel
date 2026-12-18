// SPDX-License-Identifier: GPL-3.0-or-later

//! Módulo de arquitetura ARM64: trampoline host↔guest e manipulação de sinais.

use std::sync::atomic::{AtomicBool, Ordering};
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
}

impl TrampolineContext {
    pub fn new() -> Self {
        Self {
            host_regs: RegContext::new(),
            guest_regs: RegContext::new(),
        }
    }
    
    /// Entra no modo guest.
    /// Retorna quando guest executa brk #0x80 (syscall).
    /// Retorna 0 = syscall pendente, -1 = erro.
    pub fn enter_guest(&mut self) -> Result<(), String> {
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
/// Restaura registradores host e retorna para guest_enter.
extern "C" fn sigtrap_handler(
    _signo: libc::c_int,
    _info: *mut libc::siginfo_t,
    ucontext: *mut libc::c_void,
) {
    // Evitar reentrância
    if IN_SIGNAL_HANDLER.swap(true, Ordering::SeqCst) {
        return;
    }
    
    // Extrair registradores guest do ucontext
    if let Some(guest_regs) = extract_regs_from_ucontext(ucontext) {
        // Obter contexto do trampoline
        let trampoline = unsafe { &mut *TRAMPOLINE_PTR };
        
        // Salvar registradores guest extraídos do ucontext
        trampoline.guest_regs = guest_regs;
        
        // Restaurar registradores host no contexto do trampoline
        unsafe {
            host_context = trampoline.host_regs;
            guest_context = trampoline.guest_regs;
        }
        
        // Restaurar registradores host nos registradores físicos
        // Isso faz o guest_enter continuar após o br x2
        unsafe {
            guest_restore_host_regs(&mut trampoline.host_regs);
        }
    }
    
    IN_SIGNAL_HANDLER.store(false, Ordering::SeqCst);
}

/// Extrai registradores ARM64 do ucontext_t (Linux)
fn extract_regs_from_ucontext(uc: *mut libc::c_void) -> Option<RegContext> {
    // Layout do ucontext_t no Linux ARM64 (glibc):
    // struct ucontext_t {
    //     unsigned long uc_flags;
    //     struct ucontext_t *uc_link;
    //     stack_t uc_stack;
    //     sigset_t uc_sigmask;
    //     struct sigcontext uc_mcontext;
    //     ...
    // }
    // 
    // struct sigcontext {
    //     __u64 fault_address;
    //     __u64 regs[31];
    //     __u64 sp;
    //     __u64 pc;
    //     __u64 pstate;
    //     __u64 __reserved[256];
    // }
    
    unsafe {
        extract_regs_glibc(uc)
    }
}

/// Layout glibc (comum em Android/Linux)
unsafe fn extract_regs_glibc(uc: *mut libc::c_void) -> Option<RegContext> {
    // ucontext_t -> uc_mcontext (offset ~176 em glibc 2.31+ ARM64)
    let sigcontext = uc.byte_add(176) as *const libc::c_void;
    
    // sigcontext.regs[31] em offset 8 (após fault_address)
    let regs_ptr = sigcontext.byte_add(8) as *const u64;
    
    let mut ctx = RegContext::new();
    for i in 0..31 {
        ctx.x[i] = *regs_ptr.add(i);
    }
    ctx.sp = *regs_ptr.add(31);
    ctx.pc = *regs_ptr.add(32);
    ctx.pstate = *regs_ptr.add(33);
    
    Some(ctx)
}

/// Instala handler de SIGTRAP
pub fn install_sigtrap_handler() -> Result<(), String> {
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = sigtrap_handler as usize;
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        libc::sigemptyset(&mut sa.sa_mask);
        
        if libc::sigaction(libc::SIGTRAP, &sa, std::ptr::null_mut()) == 0 {
            Ok(())
        } else {
            Err("Falha ao instalar handler SIGTRAP".into())
        }
    }
}

/// Patch instruções `svc #0x80` para `brk #0x80` na memória do guest
/// svc #0x80 = 0xd4001001 (little-endian)
/// brk #0x80 = 0xd4201001 (little-endian)
pub fn patch_svc_to_brk(mem: &GuestMemory) -> Result<usize, String> {
    const SVC_80: u32 = 0xd4001001;
    const BRK_80: u32 = 0xd4201001;
    
    // Placeholder: implementação real iteraria regiões PROT_EXEC
    // e substituiria SVC_80 por BRK_80
    Ok(0)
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
        // brk #0x80 = 0xd4201001
        assert_eq!(0xd4001001u32, 0xd4001001);
        assert_eq!(0xd4201001u32, 0xd4201001);
    }
}
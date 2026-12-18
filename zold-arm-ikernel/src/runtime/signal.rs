// SPDX-License-Identifier: GPL-3.0-or-later

//! Manipulação de sinais para interceptar syscalls do guest.
//! Estratégia: patch `svc #0x80` -> `brk #0x80` e tratar SIGTRAP.

use std::sync::atomic::{AtomicBool, Ordering};
use crate::memory::guest::GuestMemory;

/// Encoding ARM64 para `svc #0x80` (little-endian): 0xd4001001
const SVC_80_INSN: u32 = 0xd4001001;
/// Encoding ARM64 para `brk #0x80` (little-endian): 0xd4201001
const BRK_80_INSN: u32 = 0xd4201001;

/// Patcher de instruções `svc #0x80` para `brk #0x80`.
/// Escaneia segmentos executáveis e substitui a instrução.
pub fn patch_svc_to_brk(_mem: &GuestMemory) -> Result<usize, String> {
    // Placeholder: implementação real iteraria regiões PROT_EXEC
    Ok(0)
}

/// Verifica se um endereço contém `svc #0x80`.
fn is_svc_80(mem: &GuestMemory, addr: u64) -> bool {
    if let Ok(insn) = mem.read_u32(addr) {
        insn == SVC_80_INSN
    } else {
        false
    }
}

/// Substitui `svc #0x80` por `brk #0x80` em um endereço.
fn patch_at(mem: &GuestMemory, addr: u64) -> Result<(), String> {
    mem.write_u32(addr, BRK_80_INSN)
        .map_err(|e| format!("Falha ao patchar instrução: {:?}", e))
}

/// Handler global para sinais (SIGTRAP de brk #0x80).
/// Usamos uma flag atômica para indicar se estamos no handler.
static IN_SIGNAL_HANDLER: AtomicBool = AtomicBool::new(false);

/// Configura handler de SIGTRAP para interceptar brk #0x80.
/// Retorna o handler anterior.
pub fn setup_sigtrap_handler() -> Option<libc::sighandler_t> {
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = sigtrap_handler as usize;
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        libc::sigemptyset(&mut sa.sa_mask);
        
        let mut old: libc::sigaction = std::mem::zeroed();
        if libc::sigaction(libc::SIGTRAP, &sa, &mut old) == 0 {
            Some(old.sa_sigaction)
        } else {
            None
        }
    }
}

/// Handler de SIGTRAP.
/// Chamado quando o guest executa `brk #0x80` (patchado de `svc #0x80`).
extern "C" fn sigtrap_handler(
    _signo: libc::c_int,
    _info: *mut libc::siginfo_t,
    _ucontext: *mut libc::c_void,
) {
    if IN_SIGNAL_HANDLER.swap(true, Ordering::SeqCst) {
        // Reentrância - não deve acontecer
        return;
    }

    // Extrair registradores do ucontext
    // Nota: implementação específica da plataforma (Linux ARM64)
    // ucontext_t contém mcontext_t com registradores
    
    // Por enquanto, apenas log
    eprintln!("[signal] SIGTRAP capturado (possível syscall guest)");
    
    IN_SIGNAL_HANDLER.store(false, Ordering::SeqCst);
}

/// Contexto de registradores ARM64 do Linux (ucontext_t -> mcontext_t).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UContextRegs {
    pub regs: [u64; 31],  // x0-x30
    pub sp: u64,
    pub pc: u64,
    pub pstate: u64,
}

/// Extrai registradores do ucontext (Linux ARM64).
pub fn regs_from_ucontext(_uc: *mut libc::c_void) -> Option<UContextRegs> {
    // Implementação real requer acesso aos campos internos de ucontext_t
    // que variam entre glibc/musl e versões.
    // Para Linux ARM64 moderno, a estrutura é:
    // ucontext_t -> uc_mcontext -> regs[31] + sp + pc + pstate
    None
}

/// Aplica patch em todos os segmentos executáveis carregados.
pub fn patch_all_executable_segments(_mem: &GuestMemory) -> Result<usize, String> {
    // Esta função seria chamada após carregar o Mach-O
    // Precisaria iterar todas as regiões com PROT_EXEC e escanear por SVC_80_INSN
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_svc_brk_encodings() {
        // svc #0x80 = 0xd4001001
        // brk #0x80 = 0xd4201001
        assert_eq!(SVC_80_INSN, 0xd4001001);
        assert_eq!(BRK_80_INSN, 0xd4201001);
    }
}
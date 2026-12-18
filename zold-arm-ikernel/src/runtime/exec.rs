// SPDX-License-Identifier: GPL-3.0-or-later

//! Contexto de execução do guest ARM64.
//! Gerencia registradores, salta para código do guest e trata syscalls.

use std::sync::Arc;
use crate::memory::guest::{GuestMemory, GuestMemError};
use crate::darwin::{Bsd, Mach};

/// Registradores ARM64 (contexto de usuário).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GuestRegs {
    pub x: [u64; 31],  // x0-x30
    pub sp: u64,       // stack pointer
    pub pc: u64,       // program counter
    pub pstate: u64,   // process state
}

/// Estado do thread guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    Ready,
    Running,
    Syscall,
    Exited,
    Faulted,
}

/// Thread de execução do guest.
pub struct GuestThread {
    pub regs: GuestRegs,
    pub state: ThreadState,
    pub pid: usize,
    pub tid: usize,
}

impl GuestThread {
    pub fn new(pid: usize, tid: usize) -> Self {
        Self {
            regs: GuestRegs::default(),
            state: ThreadState::Ready,
            pid,
            tid,
        }
    }

    /// Configura estado inicial para entrada no guest.
    pub fn setup_entry(&mut self, entry: u64, stack_top: u64, argc: u64, argv: u64, envp: u64) {
        self.regs.pc = entry;
        self.regs.sp = stack_top;
        // ARM64 ABI: x0=argc, x1=argv, x2=envp
        self.regs.x[0] = argc;
        self.regs.x[1] = argv;
        self.regs.x[2] = envp;
        // x18 é reservado (platform register), x29=fp, x30=lr
        self.regs.x[29] = 0; // fp
        self.regs.x[30] = 0; // lr
        self.state = ThreadState::Running;
    }
}

/// Contexto de execução principal.
pub struct ExecContext {
    pub memory: Arc<GuestMemory>,
    pub threads: Vec<GuestThread>,
    pub bsd: Bsd,
    pub mach: Mach,
    pub current_thread: usize,
}

impl ExecContext {
    pub fn new(memory: Arc<GuestMemory>) -> Self {
        Self {
            memory,
            threads: Vec::new(),
            bsd: Bsd::new(),
            mach: Mach::new(),
            current_thread: 0,
        }
    }

    /// Cria uma nova thread guest.
    pub fn create_thread(&mut self, pid: usize) -> usize {
        let tid = self.threads.len();
        self.threads.push(GuestThread::new(pid, tid));
        tid
    }

    /// Obtém thread atual mutável.
    pub fn current_thread_mut(&mut self) -> &mut GuestThread {
        &mut self.threads[self.current_thread]
    }

    /// Obtém thread atual imutável.
    pub fn current_thread(&self) -> &GuestThread {
        &self.threads[self.current_thread]
    }

    /// Executa syscall BSD com acesso à memória do guest.
    pub fn do_bsd_syscall(&mut self, num: u64, args: [u64; 6]) -> u64 {
        self.bsd.syscall(&self.memory, num, args)
    }

    /// Executa trap Mach.
    pub fn do_mach_trap(&mut self, num: u64, args: [u64; 6]) -> u64 {
        self.mach.trap(num, args)
    }

    /// Dispatch principal de syscall/trap.
    /// Números BSD: 1-500 aprox; Mach: 0x1000000+ (ou range separado).
    pub fn dispatch_syscall(&mut self, num: u64, args: [u64; 6]) -> u64 {
        // BSD syscalls (1..=500 aproximadamente)
        if num > 0 && num <= 500 {
            return self.do_bsd_syscall(num, args);
        }
        // Mach traps (convenção: números altos ou via tabela separada)
        if num >= 0x1000000 {
            return self.do_mach_trap(num - 0x1000000, args);
        }
        // Desconhecido
        -38i64 as u64 // ENOSYS
    }

    /// Lê string da memória do guest.
    pub fn read_guest_cstring(&self, addr: u64) -> Result<String, GuestMemError> {
        let mut result = String::new();
        let mut addr = addr;
        loop {
            let byte = self.memory.read_u8(addr)?;
            if byte == 0 {
                break;
            }
            result.push(byte as char);
            addr += 1;
        }
        Ok(result)
    }
}

/// Estende GuestMemory com leitura de u8 para conveniência.
trait GuestMemoryExt {
    fn read_u8(&self, addr: u64) -> Result<u8, GuestMemError>;
    fn write_u8(&self, addr: u64, val: u8) -> Result<(), GuestMemError>;
}

impl GuestMemoryExt for GuestMemory {
    fn read_u8(&self, addr: u64) -> Result<u8, GuestMemError> {
        let mut buf = [0u8; 1];
        self.read(addr, &mut buf)?;
        Ok(buf[0])
    }

    fn write_u8(&self, addr: u64, val: u8) -> Result<(), GuestMemError> {
        self.write(addr, &[val])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::guest::create_default_guest_memory;

    #[test]
    fn test_exec_context_creation() {
        let mem = Arc::new(create_default_guest_memory());
        let ctx = ExecContext::new(mem);
        assert_eq!(ctx.threads.len(), 0);
    }

    #[test]
    fn test_thread_creation() {
        let mem = Arc::new(create_default_guest_memory());
        let mut ctx = ExecContext::new(mem);
        let tid = ctx.create_thread(1);
        assert_eq!(tid, 0);
        assert_eq!(ctx.threads.len(), 1);
    }

    #[test]
    fn test_syscall_dispatch_unknown() {
        let mem = Arc::new(create_default_guest_memory());
        let mut ctx = ExecContext::new(mem);
        let result = ctx.dispatch_syscall(9999, [0; 6]);
        assert_eq!(result, -38i64 as u64); // ENOSYS
    }
}
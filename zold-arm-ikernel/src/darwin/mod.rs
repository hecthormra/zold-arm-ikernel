// SPDX-License-Identifier: GPL-3.0-or-later

//! Interfaces de compatibilidade Darwin.
//! Chamadas de sistema BSD, traps Mach, IPC e MIG (modelado após
//! `kernel/bsd*.cpp`, `kernel/mach.cpp`, `kernel/mig.cpp` do iDroid).

pub mod bsd;
pub mod mach;

pub use bsd::*;
pub use mach::*;

/// Resultado de uma interface Darwin.
pub type DarwinResult = u64;

/// Constante ENOSYS (função não implementada).
pub const ENOSYS: u64 = -38i64 as u64;

/// Interface Darwin principal. Expõe chamadas BSD e traps Mach ao convidado.
pub struct Darwin {
    bsd: Bsd,
    mach: Mach,
}

impl Darwin {
    pub fn new() -> Self {
        Self {
            bsd: Bsd::new(),
            mach: Mach::new(),
        }
    }

    /// Dispatch de syscall BSD pelo número.
    pub fn bsd_syscall(&self, mem: &crate::memory::GuestMemory, number: u64, args: [u64; 6]) -> DarwinResult {
        self.bsd.syscall(mem, number, args)
    }

    /// Dispatch de trap Mach pelo número.
    pub fn mach_trap(&self, number: u64, args: [u64; 6]) -> DarwinResult {
        self.mach.trap(number, args)
    }
}

impl Default for Darwin {
    fn default() -> Self {
        Self::new()
    }
}

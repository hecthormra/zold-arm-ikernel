// SPDX-License-Identifier: GPL-3.0-or-later

//! Dispatch de traps ARM64.
//! Intercepta `svc #0x80` do convidado e responde com chamadas BSD,
//! traps Mach, IPC, etc. (modelado após `kernel/trap.cpp` do iDroid).

/// Número do syscall ARM64 svc #0x80 usado pelo convidado.
#[allow(dead_code)]
pub const SVC_NUMBER: u64 = 0x80;

/// Resultado de um trap.
pub type TrapResult = u64;

/// Dispatcher de traps. No protótipo, retorna ENOSYS para todos
/// os syscalls não implementados.
pub struct TrapDispatcher {
    seccomp_enabled: bool,
}

impl TrapDispatcher {
    pub fn new(seccomp_enabled: bool) -> Self {
        Self { seccomp_enabled }
    }

    pub fn dispatch(&self, syscall_number: u64, _args: [u64; 6]) -> TrapResult {
        // Protótipo: syscalls não implementados retornam ENOSYS (38).
        // Etapa 6 implementará interfaces Darwin progressivamente.
        match syscall_number {
            0 => 0, // no-op / exit placeholder
            _ => -38i64 as u64, // ENOSYS
        }
    }

    pub fn is_seccomp_enabled(&self) -> bool {
        self.seccomp_enabled
    }
}

impl Default for TrapDispatcher {
    fn default() -> Self {
        Self::new(false)
    }
}

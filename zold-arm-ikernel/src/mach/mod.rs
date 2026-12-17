// SPDX-License-Identifier: GPL-3.0-or-later

//! Modelo de portas e comunicação IPC Mach.
//! Portas, direitos, mensagens, port sets, MIG requests (modelado após
//! `kernel/ipc.cpp` e `kernel/mig.cpp` do iDroid).

pub struct Mach {
    // Placeholder da etapa 6.
}

impl Mach {
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for Mach {
    fn default() -> Self {
        Self::new()
    }
}

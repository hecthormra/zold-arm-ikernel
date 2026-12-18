// SPDX-License-Identifier: GPL-3.0-or-later

//! Gerenciamento eficiente de memória (otimizado para 4 GB RAM).
//! Carregamento sob demanda, compartilhamento de páginas, cache de bibliotecas.

pub mod guest;

pub use guest::{GuestMemory, GuestMemError, PROT_READ, PROT_WRITE, PROT_EXEC, create_default_guest_memory};

pub struct Memory {
    // Placeholder da etapa 3 / 4.
}

impl Memory {
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

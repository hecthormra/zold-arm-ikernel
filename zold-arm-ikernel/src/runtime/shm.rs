// SPDX-License-Identifier: GPL-3.0-or-later

//! Arena de memória compartilhada.
//! O estado do kernel compartilhado entre processos (portas, mensagens,
//! tabela de processos, superfícies) vive em uma única arena,
//! modelado após `kernel/shm.cpp` do iDroid.

/// Arena de memória compartilhada entre processos convidados.
pub struct SharedArena {
    size: usize,
    // Em uma implementação real, isto seria um mmap compartilhado.
    // No protótipo, apenas rastreamos o tamanho alocado.
}

impl SharedArena {
    pub fn new(size: usize) -> Self {
        Self { size }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }
}

impl Default for SharedArena {
    fn default() -> Self {
        Self::new(0)
    }
}

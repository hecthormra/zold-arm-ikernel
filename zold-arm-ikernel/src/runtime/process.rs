// SPDX-License-Identifier: GPL-3.0-or-later

//! Gerenciamento de processos convidados.
//! Cada processo iOS roda como um processo Linux (modelo `fork` do iDroid).

use crate::runtime::shm::SharedArena;

/// Estado de um processo convidado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    Created,
    Running,
    Stopped,
    Exited,
}

/// Um processo convidado iOS.
pub struct GuestProcess {
    pub pid: usize,
    pub state: ProcessState,
    pub entry_point: Option<usize>,
    pub stack_pointer: Option<usize>,
}

impl GuestProcess {
    pub fn new(pid: usize, _arena: &SharedArena) -> Self {
        Self {
            pid,
            state: ProcessState::Created,
            entry_point: None,
            stack_pointer: None,
        }
    }

    pub fn set_entry_point(&mut self, addr: usize) {
        self.entry_point = Some(addr);
        self.state = ProcessState::Running;
    }

    pub fn exit(&mut self) {
        self.state = ProcessState::Exited;
    }
}

impl Default for GuestProcess {
    fn default() -> Self {
        Self::new(0, &SharedArena::new(0))
    }
}

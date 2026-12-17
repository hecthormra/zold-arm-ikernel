// SPDX-License-Identifier: GPL-3.0-or-later

//! Gerenciamento do ambiente convidado.
//! Protótipo do runtime ARM64: inicialização, dispatch de traps,
//! processos convidados e arena de memória compartilhada.

pub mod trap;
pub mod process;
pub mod shm;

pub use trap::TrapDispatcher;
pub use process::GuestProcess;
pub use shm::SharedArena;

/// Configuração do runtime.
#[derive(Clone)]
pub struct RuntimeConfig {
    pub enable_seccomp: bool,
    pub shared_arena_size: usize,
    pub max_guest_processes: usize,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            enable_seccomp: false, // protótipo: seccomp desativado até validação
            shared_arena_size: 64 * 1024 * 1024, // 64 MB
            max_guest_processes: 128,
        }
    }
}

/// Runtime principal do ikernel. Substitui o XNU para o convidado iOS.
pub struct Runtime {
    config: RuntimeConfig,
    arena: SharedArena,
    trap_dispatcher: TrapDispatcher,
    processes: Vec<GuestProcess>,
}

impl Runtime {
    pub fn new() -> Self {
        Self::with_config(RuntimeConfig::default())
    }

    pub fn with_config(config: RuntimeConfig) -> Self {
        let max_proc = config.max_guest_processes;
        let arena = SharedArena::new(config.shared_arena_size);
        let trap_dispatcher = TrapDispatcher::new(config.enable_seccomp);
        Self {
            config,
            arena,
            trap_dispatcher,
            processes: Vec::with_capacity(max_proc),
        }
    }

    pub fn run(&self) {
        // Protótipo: placeholder da etapa 3.
        // O loop principal do runtime será implementado aqui.
    }

    pub fn spawn_guest(&mut self) -> Option<usize> {
        if self.processes.len() >= self.config.max_guest_processes {
            return None;
        }
        let pid = self.processes.len();
        let proc = GuestProcess::new(pid, &self.arena);
        self.processes.push(proc);
        Some(pid)
    }

    pub fn dispatch_trap(&self, syscall_number: u64, args: [u64; 6]) -> u64 {
        self.trap_dispatcher.dispatch(syscall_number, args)
    }

    pub fn arena(&self) -> &SharedArena {
        &self.arena
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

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
use crate::monitor::{MetricsCollector, SharedMetrics};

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
    metrics: MetricsCollector,
    shared_metrics: Option<SharedMetrics>,
}

impl Runtime {
    pub fn new() -> Self {
        Self::with_config(RuntimeConfig::default())
    }

    pub fn with_config(config: RuntimeConfig) -> Self {
        let max_proc = config.max_guest_processes;
        let arena = SharedArena::new(config.shared_arena_size);
        let trap_dispatcher = TrapDispatcher::new(config.enable_seccomp);
        let mut metrics = MetricsCollector::new();
        metrics.set_shared_arena(config.shared_arena_size as u64, 0);
        Self {
            config,
            arena,
            trap_dispatcher,
            processes: Vec::with_capacity(max_proc),
            metrics,
            shared_metrics: None,
        }
    }

    pub fn with_shared_metrics(config: RuntimeConfig, shared: SharedMetrics) -> Self {
        let max_proc = config.max_guest_processes;
        let arena = SharedArena::new(config.shared_arena_size);
        let trap_dispatcher = TrapDispatcher::new(config.enable_seccomp);
        let mut metrics = MetricsCollector::new();
        metrics.set_shared_arena(config.shared_arena_size as u64, 0);
        Self {
            config,
            arena,
            trap_dispatcher,
            processes: Vec::with_capacity(max_proc),
            metrics,
            shared_metrics: Some(shared),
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

    pub fn dispatch_trap(&mut self, syscall_number: u64, args: [u64; 6]) -> u64 {
        self.metrics.record_trap();
        // Registra syscall se for BSD (números 1-500 aproximadamente)
        if syscall_number > 0 && syscall_number < 500 {
            self.metrics.record_syscall();
        }
        self.trap_dispatcher.dispatch(syscall_number, args)
    }

    pub fn arena(&self) -> &SharedArena {
        &self.arena
    }

    pub fn metrics(&self) -> &MetricsCollector {
        &self.metrics
    }

    pub fn metrics_mut(&mut self) -> &mut MetricsCollector {
        &mut self.metrics
    }

    pub fn shared_metrics(&self) -> Option<&SharedMetrics> {
        self.shared_metrics.as_ref()
    }

    pub fn sync_shared_metrics(&self) {
        if let Some(shared) = &self.shared_metrics {
            let mut guard = shared.write();
            *guard = self.metrics.clone();
        }
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

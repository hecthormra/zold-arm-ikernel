// SPDX-License-Identifier: GPL-3.0-or-later

//! Gerenciamento do ambiente convidado.
//! Runtime ARM64: carregamento Mach-O, execução guest, dispatch de syscalls.

pub mod trap;
pub mod process;
pub mod shm;
pub mod exec;
pub mod signal;

pub use trap::TrapDispatcher;
pub use process::GuestProcess;
pub use shm::SharedArena;
pub use exec::{ExecContext, GuestThread, GuestRegs, ThreadState};
pub use signal::{patch_all_executable_segments, setup_sigtrap_handler};
use std::sync::Arc;
use crate::memory::guest::{GuestMemory, create_default_guest_memory, PROT_READ, PROT_WRITE};
use crate::monitor::{MetricsCollector, SharedMetrics};
use crate::loader::Loader;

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
            enable_seccomp: false,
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
    /// Memória do guest (espaço de endereçamento)
    pub guest_mem: Arc<GuestMemory>,
    /// Contexto de execução
    pub exec_ctx: ExecContext,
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
        
        let guest_mem = Arc::new(create_default_guest_memory());
        let exec_ctx = ExecContext::new(guest_mem.clone());
        
        Self {
            config,
            arena,
            trap_dispatcher,
            processes: Vec::with_capacity(max_proc),
            metrics,
            shared_metrics: None,
            guest_mem,
            exec_ctx,
        }
    }

    pub fn with_shared_metrics(config: RuntimeConfig, shared: SharedMetrics) -> Self {
        let max_proc = config.max_guest_processes;
        let arena = SharedArena::new(config.shared_arena_size);
        let trap_dispatcher = TrapDispatcher::new(config.enable_seccomp);
        let mut metrics = MetricsCollector::new();
        metrics.set_shared_arena(config.shared_arena_size as u64, 0);
        
        let guest_mem = Arc::new(create_default_guest_memory());
        let exec_ctx = ExecContext::new(guest_mem.clone());
        
        Self {
            config,
            arena,
            trap_dispatcher,
            processes: Vec::with_capacity(max_proc),
            metrics,
            shared_metrics: Some(shared),
            guest_mem,
            exec_ctx,
        }
    }

    /// Carrega e executa um binário Mach-O.
    /// Retorna o código de saída do programa.
    pub fn load_and_run(&mut self, macho_data: &[u8]) -> Result<i32, String> {
        // 1. Carregar Mach-O na memória do guest
        let entry = Loader::load_into_memory(macho_data, &self.guest_mem)
            .map_err(|e| format!("Falha ao carregar Mach-O: {:?}", e))?;
        
        // 2. Configurar stack inicial (dentro do espaço do guest: 0x100000000 - 0x200000000)
        // Stack cresce para baixo, então colocamos perto do topo do espaço de 4GB
        // Guest memory: base=0x100000000, size=0x100000000, max=0x200000000
        let stack_base = 0x1fff00000u64; // 0x200000000 - 0x1000000 = 4GB - 16MB
        let stack_size = 1024 * 1024; // 1MB
        self.guest_mem.map(stack_base, stack_size, PROT_READ | PROT_WRITE)
            .map_err(|e| format!("Falha ao mapear stack: {:?}", e))?;
        let stack_top = stack_base + stack_size;

        // 3. Criar thread principal
        let pid = 1;
        let tid = self.exec_ctx.create_thread(pid);
        let thread = self.exec_ctx.current_thread_mut();
        thread.setup_entry(entry, stack_top, 0, 0, 0); // argc=0, argv=0, envp=0

        // 4. Patch instruções svc #0x80 -> brk #0x80
        patch_all_executable_segments(&self.guest_mem)
            .map_err(|e| format!("Falha ao patchar syscalls: {:?}", e))?;

        // 5. Instalar handler de sinal
        setup_sigtrap_handler();

        // 6. Executar (placeholder - execução real requer asm trampoline)
        // Por enquanto, simulamos a execução chamando o entry point via function pointer
        // Nota: execução real requer context switch para código guest
        self.run_guest_thread(tid)?;
        
        // Extrair código de saída (simulado)
        Ok(0)
    }

    /// Executa uma thread guest (placeholder para trampoline real).
    fn run_guest_thread(&mut self, _tid: usize) -> Result<(), String> {
        // TODO: Implementar trampoline assembly que:
        // 1. Salva registradores host
        // 2. Carrega registradores guest (x0-x30, sp, pc)
        // 3. Salta para pc guest (código ARM64 nativo)
        // 4. No retorno (via brk #0x80/SIGTRAP), trata syscall
        // 5. Restaura registradores host
        Err("Execução guest não implementada - requer trampoline assembly".into())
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

// SPDX-License-Identifier: GPL-3.0-or-later

//! Gerenciamento do ambiente convidado.
//! Runtime ARM64: carregamento Mach-O, execução guest, dispatch de syscalls.

pub mod trap;
pub mod process;
pub mod shm;
pub mod exec;
pub mod signal;
pub mod arch;
mod initial_stack;

pub use trap::TrapDispatcher;
pub use initial_stack::setup_initial_stack;
pub use process::GuestProcess;
pub use shm::SharedArena;
pub use exec::{ExecContext, GuestThread, GuestRegs, ThreadState};
pub use signal::{patch_all_executable_segments, setup_sigtrap_handler};
pub use arch::{TrampolineContext, RegContext, install_sigtrap_handler, patch_svc_to_brk, set_trampoline_ptr};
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
    /// Contexto do trampoline (host↔guest)
    pub trampoline: TrampolineContext,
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
        let trampoline = TrampolineContext::new();
        
        Self {
            config,
            arena,
            trap_dispatcher,
            processes: Vec::with_capacity(max_proc),
            metrics,
            shared_metrics: None,
            guest_mem,
            exec_ctx,
            trampoline,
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
        let trampoline = TrampolineContext::new();
        
        Self {
            config,
            arena,
            trap_dispatcher,
            processes: Vec::with_capacity(max_proc),
            metrics,
            shared_metrics: Some(shared),
            guest_mem,
            exec_ctx,
            trampoline,
        }
    }

    /// Carrega e executa um binário Mach-O usando trampoline assembly.
    /// Retorna o código de saída do programa.
    pub fn load_and_run(&mut self, macho_data: &[u8]) -> Result<i32, String> {
        // 1. Carregar Mach-O na memória do guest
        let entry = Loader::load_into_memory(macho_data, &self.guest_mem)
            .map_err(|e| format!("Falha ao carregar Mach-O: {:?}", e))?;

        // Inicializa o brk logo após o load, antes de mapear a stack, para que
        // o heap do guest não colida com o stack e para que brk(0) funcione.
        let brk_start = self.guest_mem.highest_addr().unwrap_or(entry);
        self.guest_mem
            .init_brk(brk_start)
            .map_err(|e| format!("Falha ao inicializar brk: {:?}", e))?;

        // 2. Configurar stack inicial (dentro do espaço do guest: 0x100000000 - 0x200000000)
        // Stack cresce para baixo, então colocamos perto do topo do espaço de 4GB.
        // O conteúdo (argc/argv/envp/auxv) é montado em initial_stack.rs.
        const STACK_BASE: u64 = 0x1fff00000; // 0x200000000 - 0x1000000 (1MB)
        const STACK_SIZE: u64 = 1024 * 1024; // 1MB
        self.guest_mem
            .map(STACK_BASE, STACK_SIZE, PROT_READ | PROT_WRITE)
            .map_err(|e| format!("Falha ao mapear stack: {:?}", e))?;
        let initial = setup_initial_stack(
            &self.guest_mem,
            STACK_BASE,
            STACK_SIZE,
            entry,
            "zold-arm-ikernel",
        )
        .map_err(|e| format!("Falha ao montar a stack inicial: {}", e))?;

        // 3. Configurar registradores guest no trampoline
        let guest_regs = &mut self.trampoline.guest_regs;
        guest_regs.x[0] = initial.argc; // argc
        guest_regs.x[1] = initial.argv; // argv
        guest_regs.x[2] = initial.envp; // envp
        guest_regs.x[29] = 0; // FP
        guest_regs.x[30] = 0; // LR
        guest_regs.sp = initial.sp;
        guest_regs.pc = entry;
        guest_regs.pstate = 0;
        
        // 4. Patch instruções svc #0x80 -> brk #0x80
        patch_svc_to_brk(&self.guest_mem)
            .map_err(|e| format!("Falha ao patchar syscalls: {:?}", e))?;

        // 5. Instalar handler de sinal
        install_sigtrap_handler()
            .map_err(|e| format!("Falha ao instalar handler: {:?}", e))?;
        
        // 6. Definir ponteiro do trampoline para o signal handler
        set_trampoline_ptr(&mut self.trampoline as *mut TrampolineContext);

        // 7. Loop principal de execução guest
        #[cfg(target_arch = "aarch64")]
        {
            loop {
                // Entrar no guest (retorna quando há syscall)
                self.trampoline.enter_guest()
                    .map_err(|e| format!("Falha ao entrar no guest: {}", e))?;
                
                // Verificar se guest saiu (exit)
                // Convenção: se x0 == 0 e pc == 0, guest fez exit
                if self.trampoline.guest_regs.pc == 0 {
                    // Extrair código de saída de x0
                    return Ok(self.trampoline.guest_regs.x[0] as i32);
                }
                
                // Tratar syscall
                let syscall_num = self.trampoline.guest_regs.x[8]; // x8 = syscall number (ARM64 Linux)
                let args = [
                    self.trampoline.guest_regs.x[0],
                    self.trampoline.guest_regs.x[1],
                    self.trampoline.guest_regs.x[2],
                    self.trampoline.guest_regs.x[3],
                    self.trampoline.guest_regs.x[4],
                    self.trampoline.guest_regs.x[5],
                ];

                // exit(2): terminar o guest e retornar o código de saída
                if syscall_num == 1 {
                    return Ok(args[0] as i32);
                }

                // Dispatch syscall
                let result = self.exec_ctx.dispatch_syscall(syscall_num, args);

                // Retornar resultado em x0
                self.trampoline.guest_regs.x[0] = result;
                
                // Atualizar PC para instrução seguinte (brk #0x80 é 4 bytes)
                self.trampoline.guest_regs.pc += 4;
                
                // O laco volta ao topo e chama enter_guest(): ele salva o host de novo e retoma o guest.
                // (return_to_guest() era `-> !` e sobrescrevia o contexto do host: o proximo brk
                // retornaria para um endereco inexistente.)
            }
        }
        
        #[cfg(not(target_arch = "aarch64"))]
        {
            return Err("Execução guest requer host ARM64 (trampoline assembly apenas para aarch64)".into());
        }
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

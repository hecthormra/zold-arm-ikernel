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
use std::collections::HashMap;
use std::sync::Arc;
use crate::memory::guest::{GuestMemory, create_bundle_guest_memory, create_default_guest_memory, PROT_READ, PROT_WRITE, PROT_EXEC};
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
        Self::with_config_and_memory(config, Arc::new(create_default_guest_memory()), None)
    }

    fn with_config_and_memory(
        config: RuntimeConfig,
        guest_mem: Arc<GuestMemory>,
        shared_metrics: Option<SharedMetrics>,
    ) -> Self {
        let max_proc = config.max_guest_processes;
        let arena = SharedArena::new(config.shared_arena_size);
        let trap_dispatcher = TrapDispatcher::new(config.enable_seccomp);
        let mut metrics = MetricsCollector::new();
        metrics.set_shared_arena(config.shared_arena_size as u64, 0);

        let exec_ctx = ExecContext::new(guest_mem.clone());
        let mut trampoline = TrampolineContext::new();
        // O handler de trap precisa ler a instrução em PC na memória do guest.
        trampoline.guest_mem = Some(guest_mem.clone());

        Self {
            config,
            arena,
            trap_dispatcher,
            processes: Vec::with_capacity(max_proc),
            metrics,
            shared_metrics,
            guest_mem,
            exec_ctx,
            trampoline,
        }
    }

    /// Runtime para bundles iOS: memória de 8GB (cache do dyld até ~0x217304000).
    pub fn new_bundle() -> Self {
        Self::with_config_and_memory(
            RuntimeConfig::default(),
            Arc::new(create_bundle_guest_memory()),
            None,
        )
    }

    /// Contabiliza uma syscall/trap tratada pelo loop JNI (que não passa por run()).
    pub fn record_guest_trap(&mut self, is_syscall: bool) {
        self.metrics.record_trap();
        if is_syscall {
            self.metrics.record_syscall();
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
        let mut trampoline = TrampolineContext::new();
        trampoline.guest_mem = Some(guest_mem.clone());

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

        self.run_guest_loop()
    }

    /// Loop de execução: entra no guest, dispatcha syscalls Darwin (x16) e
    /// retorna quando o guest chama exit(2) ou retorna ao pc=0.
    fn run_guest_loop(&mut self) -> Result<i32, String> {
        #[cfg(target_arch = "aarch64")]
        {
            loop {
                // Entrar no guest (retorna quando há syscall/trap)
                self.trampoline.enter_guest()
                    .map_err(|e| format!("Falha ao entrar no guest: {}", e))?;

                // Trap inválido (ex.: SIGILL em ud2): o handler registrou o
                // motivo e não deve retomar o guest.
                if let Some(err) = self.trampoline.trap_error.take() {
                    return Err(err);
                }

                // Verificar se guest saiu (convenção: pc == 0)
                if self.trampoline.guest_regs.pc == 0 {
                    // Extrair código de saída de x0
                    return Ok(self.trampoline.guest_regs.x[0] as i32);
                }

                // ABI Darwin arm64: o número da syscall/trap está em x16.
                // x16 > 0 = BSD, x16 < 0 = Mach trap, x16 == 0 = inválido.
                let raw_number = self.trampoline.guest_regs.x[16] as i64;
                let args = [
                    self.trampoline.guest_regs.x[0],
                    self.trampoline.guest_regs.x[1],
                    self.trampoline.guest_regs.x[2],
                    self.trampoline.guest_regs.x[3],
                    self.trampoline.guest_regs.x[4],
                    self.trampoline.guest_regs.x[5],
                ];

                eprintln!("[runtime] syscall raw_number={}, pc=0x{:x}, args={:?}", raw_number, self.trampoline.guest_regs.pc, args);

                match self.dispatch_darwin_syscall(raw_number, args)? {
                    Some(code) => return Ok(code as i32),
                    None => {}
                }

                // O próximo enter_guest() retoma o guest no PC após o brk.
                // LOAD_REGS_JUMP não restaura x16 do guest (ele é usado como
                // temporário/alvo de jump); o número já foi consumido aqui.
                // Convencionais de guest: escrever x16 antes de cada syscall.
            }
        }

        #[cfg(not(target_arch = "aarch64"))]
        {
            Err("Execução guest requer host ARM64 (trampoline assembly apenas para aarch64)".into())
        }
    }

    /// Dispatch de uma syscall/trap Darwin (ABI arm64) pelo valor de x16.
    ///
    /// - x16 > 0: syscall BSD (a dispatch_bsd trata 1..=500).
    /// - x16 < 0: trap Mach; a magnitude é normalizada (remove 0x1000000
    ///   quando presente, compatível com a convenção antiga).
    /// - x16 == 0: ENOSYS.
    ///
    /// Atualiza x0 com o resultado (negativo = errno) e o bit CARRY (29)
    /// do PSTATE do guest. Retorna Some(código) apenas para exit(2).
    pub(crate) fn dispatch_darwin_syscall(
        &mut self,
        raw_number: i64,
        args: [u64; 6],
    ) -> Result<Option<u64>, String> {
        const PSTATE_C: u64 = 1 << 29;

        if raw_number == 1 {
            // BSD exit: não retorna, o guest termina.
            return Ok(Some(args[0]));
        }

        let result = if raw_number > 0 {
            self.exec_ctx.dispatch_syscall(raw_number as u64, args)
        } else if raw_number < 0 {
            let mag = (-raw_number) as u64;
            let mach_num = if mag >= 0x1000000 {
                mag - 0x1000000
            } else {
                mag
            };
            self.exec_ctx.do_mach_trap(mach_num, args)
        } else {
            -38i64 as u64 // ENOSYS
        };

        let is_err = (result as i64) < 0;
        let ps = &mut self.trampoline.guest_regs.pstate;
        *ps = (*ps & !PSTATE_C) | if is_err { PSTATE_C } else { 0 };
        self.trampoline.guest_regs.x[0] = result;
        self.trampoline.guest_regs.pc = self.trampoline.guest_regs.pc.wrapping_add(4);

        Ok(None)
    }

    /// Carrega um bundle iOS (executável + dylibs) e executa.
    ///
    /// `bundle_root` é a raiz do bundle: caminhos de instalação como
    /// `/usr/lib/libSystem.B.dylib` são resolvidos sob essa raiz. `tls` monta
    /// um TCB mínimo em x18 (ABI arm64 Darwin, TPIDRRO_EL0) para o executável.
    pub fn load_and_run_bundle(
        &mut self,
        main_data: &[u8],
        bundle_root: &std::path::Path,
        exe_name: &str,
    ) -> Result<i32, String> {
        // Endereço do stub genérico (`ret`) usado como fallback para binds de
        // símbolos não encontrados que não têm um stub de syscall dedicado.
        const STUB_ADDR: u64 = 0x2e0000000;

        let stub_symbols: HashMap<String, u64> =
            crate::loader::stub_addresses().into_iter().collect();
        let stub_bytes: Vec<(String, Vec<u8>)> = crate::loader::stub_bytes();

        let entry = crate::loader::load_bundle(
            &self.guest_mem,
            main_data,
            bundle_root,
            STUB_ADDR,
            &stub_symbols,
            &stub_bytes,
        )
        .map_err(|e| format!("Falha ao carregar bundle: {}", e))?;

        // Inicializa o brk após todas as imagens (dylibs incluídas), antes da stack.
        let brk_start = self.guest_mem.highest_addr().unwrap_or(entry);
        self.guest_mem
            .init_brk(brk_start)
            .map_err(|e| format!("Falha ao inicializar brk: {:?}", e))?;

        // Stack inicial perto do topo do espaço de 4GB.
        const STACK_BASE: u64 = 0x2f0000000; // 0x300000000 - 0x1000000 (acima do cache)
        const STACK_SIZE: u64 = 1024 * 1024;
        self.guest_mem
            .map(STACK_BASE, STACK_SIZE, PROT_READ | PROT_WRITE)
            .map_err(|e| format!("Falha ao mapear stack: {:?}", e))?;
        let initial =
            setup_initial_stack(&self.guest_mem, STACK_BASE, STACK_SIZE, entry, exe_name)
                .map_err(|e| format!("Falha ao montar a stack inicial: {}", e))?;

        // TCB mínimo: x18 (TPIDRRO_EL0 no Darwin arm64) aponta para aqui.
        // [x18+8] = 0 faz __error usar o _errno estático do libsystem_kernel.
        const TCB_BASE: u64 = 0x100020000;
        const TCB_SIZE: u64 = 0x100000; // 1 MB
        const TCB_MID: u64 = 0x100080000;
        self.guest_mem
            .map(TCB_BASE, TCB_SIZE, PROT_READ | PROT_WRITE)
            .map_err(|e| format!("Falha ao mapear TCB: {:?}", e))?;
        self.guest_mem
            .write(TCB_MID + 8, &0u64.to_le_bytes())
            .map_err(|e| format!("Falha ao inicializar TCB: {:?}", e))?;

        // Registradores guest.
        let guest_regs = &mut self.trampoline.guest_regs;
        guest_regs.x[0] = initial.argc;
        guest_regs.x[1] = initial.argv;
        guest_regs.x[2] = initial.envp;
        guest_regs.x[18] = TCB_MID; // TCB / TLS
        guest_regs.x[29] = 0;
        guest_regs.x[30] = 0;
        guest_regs.sp = initial.sp;
        guest_regs.pc = entry;
        guest_regs.pstate = 0;

        // Patch svc #0x80 -> brk #0x80 e MRS x?, TPIDRRO_EL0 -> MOV x?, x18.
        patch_svc_to_brk(&self.guest_mem)
            .map_err(|e| format!("Falha ao patchar syscalls/TLS: {:?}", e))?;

        install_sigtrap_handler()
            .map_err(|e| format!("Falha ao instalar handler: {:?}", e))?;

        set_trampoline_ptr(&mut self.trampoline as *mut TrampolineContext);

        self.run_guest_loop()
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

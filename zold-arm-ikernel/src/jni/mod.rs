// SPDX-License-Identifier: GPL-3.0-or-later

//! JNI bindings para zold-arm-ikernel.
//! Expõe funções do runtime para Kotlin via JNI.

use std::os::raw::{c_int, c_long, c_void};
use jni::objects::{JClass, JString};
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;
use crate::runtime::Runtime;
use crate::loader::Loader;
use crate::memory::guest::create_default_guest_memory;

/// Último erro de carga/execução, lido pelo Kotlin via nativeGetLastError.
static LAST_ERROR: parking_lot::Mutex<String> = parking_lot::Mutex::new(String::new());

fn set_last_error(msg: String) {
    let msg_for_log = msg.clone();
    *LAST_ERROR.lock() = msg;
    #[cfg(target_os = "android")]
    unsafe {
        extern "C" {
            fn __android_log_write(prio: c_int, tag: *const u8, text: *const u8) -> c_int;
        }
        let tag = b"zold-arm-ikernel\0";
        if let Ok(cmsg) = std::ffi::CString::new(msg_for_log.as_bytes()) {
            __android_log_write(6, tag.as_ptr(), cmsg.as_ptr());
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        eprintln!("zold-arm-ikernel: {}", msg_for_log);
    }
}

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const std::os::raw::c_char, text: *const std::os::raw::c_char) -> c_int;
}

/// Linhas de diagnóstico do lado nativo; o Kotlin as drena e mostra na tela.
static LOG_BUF: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());
static ITER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Escreve no logcat (tag ZoldIkernel) e guarda para a UI.
fn nlog(msg: String) {
    if let (Ok(tag), Ok(txt)) = (
        std::ffi::CString::new("ZoldIkernel"),
        std::ffi::CString::new(msg.replace('\0', " ")),
    ) {
        unsafe {
            __android_log_write(4, tag.as_ptr(), txt.as_ptr());
        }
    }
    let mut buf = LOG_BUF.lock();
    if buf.len() < 300 {
        buf.push(msg);
    }
}

/// Entrega (e limpa) as linhas de diagnóstico acumuladas.
///
/// # Safety
/// Chamado via JNI.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeDrainLog(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let text = std::mem::take(&mut *LOG_BUF.lock()).join("\n");
    env.new_string(text).unwrap().into_raw()
}

/// Handle opaco para o Runtime (ponteiro como jlong)
type RuntimeHandle = jlong;

/// Cria um novo runtime e retorna handle.
/// 
/// # Safety
/// Chamado via JNI.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeCreateRuntime(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    let runtime = Box::new(Runtime::new());
    Box::into_raw(runtime) as jlong
}

/// Libera o runtime.
/// 
/// # Safety
/// Chamado via JNI.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeDestroyRuntime(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle != 0 {
        let _ = Box::from_raw(handle as *mut Runtime);
    }
}

/// Carrega um binário Mach-O na memória do guest.
/// Retorna o endereço do entry point ou 0 em erro.
/// 
/// # Safety
/// Chamado via JNI. `macho_data` deve ser um array de bytes válido.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeLoadMachO(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    macho_data: jni::objects::JByteArray,
) -> jlong {
    let runtime = &mut *(handle as *mut Runtime);
    
    // Converter JByteArray para Vec<u8>
    let data = match env.convert_byte_array(macho_data) {
        Ok(d) => d,
        Err(e) => {
            set_last_error(format!("convert_byte_array: {:?}", e));
            return 0;
        }
    };

    match Loader::load_into_memory(&data, &runtime.guest_mem) {
        Ok(entry) => {
            // Patch svc #0x80 -> brk #0x80 no código carregado.
            // O initRuntime pode ter rodado ANTES do load (não havia código
            // para patchar), então patcha novamente aqui para garantir.
            if let Err(e) = crate::runtime::arch::patch_svc_to_brk(&runtime.guest_mem) {
                set_last_error(format!("patch_svc_to_brk: {:?}", e));
                return 0;
            }
            // Inicializa o brk após o load (antes do setup da stack no nativeSetupGuest).
            let brk_start = runtime.guest_mem.highest_addr().unwrap_or(entry as u64);
            if let Err(e) = runtime.guest_mem.init_brk(brk_start) {
                set_last_error(format!("init_brk(0x{:x}): {:?}", brk_start, e));
                return 0;
            }
            entry as jlong
        }
        Err(e) => {
            set_last_error(format!("load_into_memory ({} bytes): {:?}", data.len(), e));
            0
        }
    }
}

/// Retorna a descrição do último erro registrado pelo lado nativo.
///
/// # Safety
/// Chamado via JNI.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeGetLastError(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let msg = LAST_ERROR.lock().clone();
    env.new_string(msg).unwrap().into_raw()
}

/// Configura stack e registradores iniciais para execução.
/// 
/// # Safety
/// Chamado via JNI.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeSetupGuest(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    entry: jlong,
    stack_base: jlong,
    stack_size: jlong,
) -> jint {
    let runtime = &mut *(handle as *mut Runtime);
    
    use crate::memory::guest::{PROT_READ, PROT_WRITE};
    
    // Stack padrão (o Kotlin passa os mesmos valores; defaults para
    // chamadas diretas/nativas sem argumentos úteis).
    let stack_base = if stack_base > 0 { stack_base as u64 } else { 0x1FFF00000 };
    let stack_size = if stack_size > 0 { stack_size as u64 } else { 1024 * 1024 };

    // Mapear stack e montar argc/argv/envp/auxv (layout ABI Darwin/arm64).
    if runtime
        .guest_mem
        .map(stack_base, stack_size, PROT_READ | PROT_WRITE)
        .is_err()
    {
        return -1;
    }
    let initial = match crate::runtime::setup_initial_stack(
        &runtime.guest_mem,
        stack_base,
        stack_size,
        entry as u64,
        "zold-arm-ikernel",
    ) {
        Ok(s) => s,
        Err(e) => {
            nlog(format!("setup: falha ao montar a stack inicial: {e}"));
            return -1;
        }
    };

    // Configurar registradores guest no trampoline
    let guest_regs = &mut runtime.trampoline.guest_regs;
    guest_regs.x[0] = initial.argc; // argc
    guest_regs.x[1] = initial.argv; // argv
    guest_regs.x[2] = initial.envp; // envp
    guest_regs.x[29] = 0; // FP
    guest_regs.x[30] = 0; // LR
    guest_regs.sp = initial.sp;
    guest_regs.pc = entry as u64;
    guest_regs.pstate = 0;
    nlog(format!(
        "setup: pc=0x{:x} sp=0x{:x} argc={} argv=0x{:x}",
        guest_regs.pc, guest_regs.sp, guest_regs.x[0], guest_regs.x[1]
    ));
    ITER.store(0, std::sync::atomic::Ordering::Relaxed);

    0 // sucesso
}

/// Executa uma iteração do loop guest (syscall).
/// Retorna 0 = syscall tratada, 1 = guest exited, -1 = erro.
/// 
/// # Safety
/// Chamado via JNI.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeRunGuestIteration(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    let runtime = &mut *(handle as *mut Runtime);
    
    let n = ITER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let verbose = n < 40;
    if verbose {
        let g = &runtime.trampoline.guest_regs;
        nlog(format!("iter {n}: entrando pc=0x{:x} sp=0x{:x}", g.pc, g.sp));
    }

    // Entrar no guest
    if let Err(e) = runtime.trampoline.enter_guest() {
        nlog(format!("iter {n}: enter_guest falhou: {e}"));
        return -1;
    }

    if verbose {
        let g = &runtime.trampoline.guest_regs;
        nlog(format!(
            "iter {n}: voltou pc=0x{:x} x16=0x{:x} x0=0x{:x} pstate=0x{:x}",
            g.pc, g.x[16], g.x[0], g.pstate
        ));
    }

    // Trap inválido (ex.: SIGILL em ud2): o handler registrou o motivo.
    if let Some(err) = runtime.trampoline.trap_error.take() {
        nlog(format!("iter {n}: trap inválido: {err}"));
        return -1;
    }

    // Verificar se guest saiu (convenção: pc == 0)
    if runtime.trampoline.guest_regs.pc == 0 {
        nlog(format!("iter {n}: pc == 0, tratado como saída do guest"));
        return 1; // exit
    }

    // ABI Darwin arm64: número da syscall/trap em x16
    // (>0 BSD, <0 Mach, 0 inválido). O helper atualiza x0, o PC e o carry
    // do PSTATE do guest.
    let raw_number = runtime.trampoline.guest_regs.x[16] as i64;
    let args = [
        runtime.trampoline.guest_regs.x[0],
        runtime.trampoline.guest_regs.x[1],
        runtime.trampoline.guest_regs.x[2],
        runtime.trampoline.guest_regs.x[3],
        runtime.trampoline.guest_regs.x[4],
        runtime.trampoline.guest_regs.x[5],
    ];

    runtime.record_guest_trap(raw_number > 0);

    // write(1|2, buf, len): mostra a saída do guest (stdout não chega ao Android)
    if raw_number == 4 && (args[0] == 1 || args[0] == 2) {
        let len = args[2].min(512) as usize;
        let mut buf = vec![0u8; len];
        if runtime.guest_mem.read(args[1], &mut buf).is_ok() {
            nlog(format!("guest stdout: {}", String::from_utf8_lossy(&buf).trim_end()));
        }
    }

    match runtime.dispatch_darwin_syscall(raw_number, args) {
        Ok(Some(code)) => {
            nlog(format!("iter {n}: guest chamou exit({code})"));
            1 // exit
        }
        Ok(None) => 0,    // continua
        Err(e) => {
            nlog(format!("iter {n}: erro no dispatch (x16={}): {}", raw_number, e));
            -1
        }
    }
}

/// Inicializa handlers de sinal e patch de syscalls.
/// 
/// # Safety
/// Chamado via JNI.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeInitRuntime(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    let runtime = &mut *(handle as *mut Runtime);
    
    use crate::runtime::arch::{install_sigtrap_handler, patch_svc_to_brk, set_trampoline_ptr};
    
    // Patch syscalls
    if let Err(_) = patch_svc_to_brk(&runtime.guest_mem) {
        return -1;
    }
    
    // Instalar signal handler
    if let Err(_) = install_sigtrap_handler() {
        return -2;
    }
    
    // Definir ponteiro do trampoline
    set_trampoline_ptr(&mut runtime.trampoline as *mut _);
    
    0
}

/// Obtém string de log do runtime (para debug).
/// 
/// # Safety
/// Chamado via JNI.
#[no_mangle]
pub unsafe extern "C" fn Java_com_zold_iosarm_IkernelNative_nativeGetLog(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let runtime = &*(handle as *const Runtime);
    let metrics = runtime.metrics();
    let log = format!(
        "Traps: {}, Syscalls: {}, Mem: {} KB",
        metrics.trap_count(),
        metrics.syscall_count(),
        metrics.memory_used_kb()
    );
    env.new_string(log).unwrap().into_raw()
}
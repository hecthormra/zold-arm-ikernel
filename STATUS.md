# ZOLD ARM — Implementation status (honest)

This file describes what is actually implemented in the code today, vs. what is only scaffolded. The MANUAL.md roadmap stages are **not** "done" in the sense of a working iOS runtime; they reflect incremental prototypes.

## Summary

| Area | State | Notes |
|---|---|---|
| Mach-O parser/loader | **implemented (read/validate/load)** | Parses headers, load commands, segments/sections, dylibs; bounds-checked. `load_into_memory` maps segments into guest memory with real `mmap`/`mprotect` and copies data. Does **not** resolve symbols, do lazy binding, or run dyld. |
| Runtime loop | **prototype (validated in qemu)** | ARM64 trampoline enters guest code natively; `svc #0x80` patched to `brk #0x80`, SIGILL/SIGTRAP handler modifies `ucontext` and returns; `exit` detected. A synthetic `write`+`exit` guest runs and exits 0 under qemu-aarch64. The initial stack (argc/argv/envp/auxv with `AT_PAGESZ`, `AT_ENTRY`, `AT_RANDOM`, `AT_EXECFN`, `AT_UID`) is built by `runtime/initial_stack.rs` and validated by `examples/bsd_guest.s`. On Android the handler uses the **typed bionic `ucontext_t`** (`uc_mcontext` at 0xA8) instead of glibc-style offset heuristics, so the trap is resumed correctly on device. **Not validated on a physical Android device yet.** |
| Trap dispatch | **prototype** | Routes by syscall number; unknown -> `-ENOSYS`. Trap uses `brk`/SIGILL+SIGTRAP (not seccomp). |
| BSD syscalls | **partial, scalar/fd surface validated in qemu** | `exit`, `read`, `write`, `close`, `getpid`, `lseek`, `open` (with Darwin→Linux flag translation), `access`, `unlink`, `mkdir`, `symlink`, `readlink`, `dup`, `dup2`, `pipe`, `fcntl` (`F_DUPFD`/`F_GETFD`/`F_SETFD`), `ioctl` (`TIOCGWINSZ`), `getuid`/`geteuid`/`getgid`/`egid`/`getppid`, `gettimeofday`, and memory `mmap`/`munmap`/`mprotect`/`madvise`/`msync`/`mincore` plus a runtime `brk` extension. `examples/bsd_guest.s` exercises the scalar/fd surface end-to-end under qemu-aarch64 and prints `BSDOK`/exit 0 (3/3 runs, including re-execution with `EEXIST` on `mkdir`). No threads/multiprocess; the `mlock` family returns `ENOSYS`; `gettimeofday` does not emulate `mach_absolute_time` (returns 0). |
| Mach traps | **stubs** | `mach_reply_port` returns a fixed port; others return `KERN_NOT_SUPPORTED`/noop. No real IPC. |
| Memory / processes | **partial** | `GuestMemory` is a split/merge region allocator with real `mmap`/`munmap`/`mprotect` (4 GB space at 0x100000000), anonymous/file mappings, partial `munmap`/`mprotect` with rollback, bounded `read`/`write`, and a `brk` extension. Single guest process; no fork/exec/thread scheduler. |
| Graphics | **selection only** | Picks Vulkan/GLES/CPU by availability; `supports_metal()` is false; no rendering. |
| Android app | **JNI wired, device validation pending** | 7 JNI exports matching Kotlin symbols; loads `assets/test_guest.bin`; runs guest on a background thread with stop/timeout guards; debug APK builds. Last reported crash was a JNI export-name mismatch (`nativeCreateRuntime` vs `createRuntime`), fixed in this build — needs on-device retest. |
| Metrics | **implemented (wired)** | Counters/timestamps for traps/syscalls/memory; exposed via `nativeGetLog`. |
| Userland prep (fwprep) | **not implemented** | Documented only. No IPSW extraction / dyld shared cache handling. |
| CI / Android packaging | **manual** | No CI workflow; APK/`.so` built locally with the NDK and packaged via jniLibs. |

## Target e fases (decisão do projeto)

- **Marco 1:** userland iOS 16 real + app/processo, em execução nativa ARM64 em dispositivo Android (host Android/Linux); qemu é apenas teste/CI, não o alvo. Userland obtido legalmente pelo usuário; não incluído.
- **Sem firmware único:** não hardcodar IPSW/versão/kernel; userland como pacote versionado e runtime adaptável. Pipeline de preparação (fwprep-like) ainda não implementado.
- **iOS 26/27:** depois de iOS 16 estabilizar, via versão/plugins; não construir tudo agora.
- **Gap atual:** o repo roda guests sintéticos; dyld/shared cache, libsystem, processos/threads e Mach não estão implementados. Não há como “fingir” userland real: é trabalho explícito.

## What is needed for real iOS 16 userland

- **Loader/dyld:** load the dyld shared cache and libraries, rebase/bind, dependencies, and iOS 16 layouts (today only standalone Mach-Os).
- **Processes/threads:** create/manage iOS processes and threads, a minimal scheduler, signals.
- **Syscalls/Mach:** complete the real surface (remaining BSD, Mach traps, IPC/MIG as needed by the app).
- **Userland/app:** legally obtain the iOS 16 userland and choose a target app/process (start with a simple CLI/hello).
- **Native validation:** run on the target Android device (currently available; future SoC), without qemu.
- **iOS 26/27:** versioned adapters later, not now.

### First spike: `/bin/true` (then `/bin/ls`) with a ready iOS 16 bundle

- **Bundle:** dyld shared cache + the required libsystem/dylibs, versioned and legally obtained; define a manifest (paths, slide, build IDs) once the bundle is available.
- **Goal:** load the bundle, run the CLI as a real process — `true` exits 0, `ls` lists a directory — natively on an Android device (current and future SoC), with qemu only as a smoke test.
- **Key work:** dyld/shared-cache mapping + rebase/bind, dependent dylib loading, process launch (there is no process manager yet), and the syscall/Mach/thread surface `true`/`ls` need (start with the subset, expand iteratively), plus file access for `ls`.
- **Acceptance:** real exit codes/output, no simulated results, no qemu in the target path.
- **Out of scope for the spike:** launchd/SpringBoard, GUI/apps, full frameworks, iOS 26/27.

## What would be needed to run a tiny Mach-O "hello world"

For synthetic guests the path is implemented: load a Mach-O `__TEXT`/`__DATA` into guest memory with correct permissions, set up an initial ARM64 stack/register state (`runtime/initial_stack.rs`), intercept `svc #0x80` via `brk #0x80` + SIGTRAP and dispatch to the runtime, implement `write`/`exit`, and return from the trap. All of this is validated under qemu-aarch64 (see Test status).

What is still missing for real iOS userland: dyld + the dyld shared cache, the ObjC runtime, Apple frameworks, Mach IPC, and the much larger syscall/framework surface. Running SpringBoard/launchd/Apps is a much larger effort.

## Test status

- `zold-arm-ikernel`: `cargo test --lib` passes (58 tests) — parser, memory allocator/syscalls, runtime loop, JNI logic, graphics selection, monitor, and the new BSD syscall/flag tests; plus `tests/open_flags.rs` (1 integration test) for the Darwin→Linux `open` translation in an isolated process. Full `cargo test`: 59 passed.
- qemu-aarch64: the synthetic `write`+`exit` guest exits 0; the memory-syscall guest (`examples/mem_guest.s`, built by `examples/gen_mem_macho.rs`) prints MEMOK and exits 0, exercising mmap/mprotect/munmap/brk; the BSD syscall guest (`examples/bsd_guest.s`, built by `examples/gen_guest_macho.rs`) prints BSDOK and exits 0, exercising the initial stack/auxv, identity, gettimeofday, open flags, symlink/readlink, mkdir, pipe/dup/dup2/fcntl and ioctl (verified 3/3, including re-execution).
- Android: `cargo build --target aarch64-linux-android --release` and `./gradlew assembleDebug` succeed; the APK contains the `.so` with all 7 `native*` JNI symbols and `assets/mem_guest.bin` (fallback `assets/test_guest.bin`). The app prefers `mem_guest.bin`.
- Physical Android device: **not tested in this environment** (VM without a device/logcat). The previously reported crash was a JNI export-name mismatch; fixed in this build, needs a real-device retest.

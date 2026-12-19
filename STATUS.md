# ZOLD ARM — Implementation status (honest)

This file describes what is actually implemented in the code today, vs. what is only scaffolded. The MANUAL.md roadmap stages are **not** "done" in the sense of a working iOS runtime; they reflect incremental prototypes.

## Summary

| Area | State | Notes |
|---|---|---|
| Mach-O parser/loader | **implemented (read/validate/load)** | Parses headers, load commands, segments/sections, dylibs; bounds-checked. `load_into_memory` maps segments into guest memory with real `mmap`/`mprotect` and copies data. Standalone loading does **not** resolve symbols or do lazy binding. There is an **experimental** bundle/mini-dyld (`src/loader/dyld.rs`, `src/bundle/`) for a prepared dylib directory: it maps images, resolves dependencies/re-exports, resolves `N_INDR` aliases (using `n_value` as the target name's string-table offset) and applies `LC_DYLD_CHAINED_FIXUPS` binds/rebase (`DYLD_CHAINED_PTR_64_OFFSET`). A **synthetic** bundle (`examples/gen_userland_bundle.rs`, no Apple binaries) runs under qemu-aarch64 (`hello`, exit 0). Real iOS `/bin/ps` from the dyld shared cache is still not validated; no Apple code is included. |
| Runtime loop | **prototype (validated in qemu)** | ARM64 trampoline enters guest code natively; `svc #0x80` is patched to `brk #0x80` (encoded `0xd4201000`; `0xd4201001` is not a valid `brk` encoding), and the SIGILL/SIGTRAP handler validates the instruction at PC, aborting on anything else. Syscall numbers are read from `x16` (`>0` BSD, `<0` Mach trap); results go to `x0` (negative = errno) with the CARRY bit (PSTATE 29) set on error. `exit` is detected. The builtin test (hello output, illegal-instruction rejection, carry/errno), `MEMOK` and `BSDOK` pass under qemu-aarch64. The initial stack (argc/argv/envp/auxv with `AT_PAGESZ`, `AT_ENTRY`, `AT_RANDOM`, `AT_EXECFN`, `AT_UID`) is built by `runtime/initial_stack.rs` and validated by `examples/bsd_guest.s`. On Android the handler uses the typed bionic `ucontext_t` (`uc_mcontext` at `0xB0`/176) instead of glibc-style offset heuristics; the code uses the struct, not the offset. **Not validated on a physical Android device.** |
| Trap dispatch | **prototype** | Routes by `x16`: `>0` BSD, `<0` Mach trap (magnitude normalized; `0x1000000` stripped), `0` → `-ENOSYS`. Invalid traps (anything other than `brk #0x80` = `0xd4201000`) set `trap_error` and abort the guest with pc/instruction/signal; they are not treated as syscalls. Negative results set `x0` and the CARRY bit. `LOAD_REGS_JUMP` usa `x16` como temporário/alvo de jump e não restaura o `x16` do guest; o número é lido antes da reentrada e os guests escrevem `x16` antes de cada syscall. Trap usa `brk`/SIGILL+SIGTRAP (sem seccomp). |
| BSD syscalls | **partial, scalar/fd surface validated in qemu** | `exit`, `read`, `write`, `close`, `getpid`, `lseek`, `open` (with Darwin→Linux flag translation), `access`, `unlink`, `mkdir`, `symlink`, `readlink`, `dup`, `dup2`, `pipe`, `fcntl` (`F_DUPFD`/`F_GETFD`/`F_SETFD`), `ioctl` (`TIOCGWINSZ`), `getuid`/`geteuid`/`getgid`/`egid`/`getppid`, `gettimeofday`, and memory `mmap`/`munmap`/`mprotect`/`madvise`/`msync`/`mincore` plus a runtime `brk` extension. `examples/bsd_guest.s` exercises the scalar/fd surface end-to-end under qemu-aarch64 and prints `BSDOK`/exit 0 (3/3 runs, including re-execution with `EEXIST` on `mkdir`). No threads/multiprocess; the `mlock` family returns `ENOSYS`; `gettimeofday` does not emulate `mach_absolute_time` (returns 0). |
| Mach traps | **stubs** | `mach_reply_port` returns a fixed port; others return `KERN_NOT_SUPPORTED`/noop. No real IPC. |
| Memory / processes | **partial** | `GuestMemory` is a split/merge region allocator with real `mmap`/`munmap`/`mprotect` (4 GB space at 0x100000000), anonymous/file mappings, partial `munmap`/`mprotect` with rollback, bounded `read`/`write`, and a `brk` extension. Single guest process; no fork/exec/thread scheduler. |
| Graphics | **selection only** | Picks Vulkan/GLES/CPU by availability; `supports_metal()` is false; no rendering. |
| Android app | **Validado em device físico (sem crash)** | 7 JNI exports matching Kotlin symbols; loads only `assets/mem_guest.bin` (no fallback; fails explicitly if missing); runs the guest on a background thread with stop/timeout guards; the debug APK builds with the new asset/Kotlin (`./gradlew assembleDebug` succeeds). Logcat no device físico confirma: lib nativa carrega, Mach-O (528 B) carrega na memória do guest, entry point `0x100001000`, runtime inicializado (sinais + patch svc→brk OK), guest configurado (stack `0x1fff00000`, pc `0x100001000`), execução do guest finalizada com `resultado=0` (exit detectado), sem SIGSEGV/SIGILL/SIGTRAP/FATAL. Métricas mostram Traps/Syscalls/Mem zeradas — contagem não incrementada no caminho JNI do device (a investigar), não é um crash. |
| Metrics | **implemented (wired)** | Counters/timestamps for traps/syscalls/memory; exposed via `nativeGetLog`. |
| Userland prep (fwprep) | **not implemented** | Documented only. No IPSW extraction / dyld shared cache handling. |
| CI / Android packaging | **manual** | No CI workflow; APK/`.so` built locally with the NDK and packaged via jniLibs. |

## Target e fases (decisão do projeto)

- **Marco 1:** userland iOS 16 real + app/processo, em execução nativa ARM64 em dispositivo Android (host Android/Linux); qemu é apenas teste/CI, não o alvo. Userland obtido legalmente pelo usuário; não incluído.
- **Sem firmware único:** não hardcodar IPSW/versão/kernel; userland como pacote versionado e runtime adaptável. Pipeline de preparação (fwprep-like) ainda não implementado.
- **iOS 26/27:** depois de iOS 16 estabilizar, via versão/plugins; não construir tudo agora.
- **Gap atual:** o repo roda guests sintéticos; existe um mini-dyld experimental parcial (bundle/dylibs) que já resolve `N_INDR` e chained fixups num bundle sintético validado em qemu, mas não executa userland real; processos/threads e Mach não estão implementados. Não há como “fingir” userland real: é trabalho explícito.

## What is needed for real iOS 16 userland

- **Loader/dyld:** standalone Mach-O loading is implemented; an experimental mini-dyld for a prepared dylib directory maps images, resolves `N_INDR` aliases and applies suggested chained fixups (validated with a synthetic bundle in qemu-aarch64). Full dyld/shared-cache/objc/frameworks/Mach IPC still needed, and real `/bin/ps` from an iOS 16 bundle is not yet executed.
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

- `zold-arm-ikernel`: `cargo test --lib` passes (63 tests, including `test_parse_symbols_resolves_nindr_alias`) — parser, memory allocator/syscalls, runtime loop, JNI logic, graphics selection, monitor, and the BSD syscall/flag tests; plus `tests/open_flags.rs` (1 integration test) for the Darwin→Linux `open` translation in an isolated process. Full `cargo test`: 64 passed.
- qemu-aarch64: the builtin test (no args) passes — hello prints exactly `hello from guest\n`, an illegal `udf` is rejected with SIGILL/PC instead of being treated as a syscall, and a negative errno in `x0` plus CARRY bit 29 is observable (`CARRYOK`); the memory-syscall guest (`examples/mem_guest.s`, built by `examples/gen_mem_macho.rs`, and the APK asset `assets/mem_guest.bin`) prints MEMOK and exits 0, exercising mmap/mprotect/munmap/brk; the BSD syscall guest (`examples/bsd_guest.s`, built by `examples/gen_guest_macho.rs`) prints BSDOK and exits 0, exercising the initial stack/auxv, identity, gettimeofday, open flags, symlink/readlink, mkdir, pipe/dup/dup2/fcntl and ioctl (verified 3/3, including re-execution). The generators now write standard Mach-O load commands (no duplicated 8-byte headers), and the handlers/patcher use the real `brk #0x80` encoding `0xd4201000`.
- Bundle/mini-dyld (experimental, **synthetic**): `examples/gen_userland_bundle.rs` builds a tiny bundle with `usr/lib/libSystem.B.dylib` (`_memcpy` code + `_strcpy` as `N_INDR` alias) and `bin/ps` (imports via `LC_DYLD_CHAINED_FIXUPS`, calls memcpy, `write(1)` and `exit(0)`). Under qemu-aarch64 (`--bundle <dir> --main bin/ps`, relative to the bundle root) it prints `hello` and exits 0. This validates mini-dyld + `N_INDR` + chained fixups on a synthetic bundle only; it does not claim real iOS userland execution (real `/bin/ps`/dyld shared cache not included or tested).
- Android: `cargo build --target aarch64-linux-android --release` and `./gradlew assembleDebug` succeed with the new `mem_guest.bin` asset and the Kotlin change (no `test_guest.bin` fallback); the APK contains the `.so` with all 7 `native*` JNI symbols and only `assets/mem_guest.bin`.
- Physical Android device: **validado via logcat** (sem crash). Confirma: lib nativa carrega, Mach-O (528 B) carrega na memória do guest, entry point `0x100001000`, runtime inicializado (sinais + patch svc→brk OK), guest configurado (stack `0x1fff00000`, pc `0x100001000`), execução finalizada com `resultado=0` (exit detectado), sem SIGSEGV/SIGILL/SIGTRAP/FATAL. Métricas zeradas no device (a investigar). Sem confirmação de saída funcional (`MEMOK`/`BSDOK`) ainda.

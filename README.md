# ZOLD ARM — iOS on Android Compatibility Runtime (experimental)

**Status: early prototype. A synthetic ARM64 guest runs under qemu-aarch64; real iOS userland is not supported.**

**Userland target:** real iOS 16 userland + an app/process, native ARM64 on a future Android device; iOS 26/27 later via versioning/plugins. No single firmware/IPSW. First spike: `/bin/true`/`/bin/ls` with a ready iOS 16 bundle (dyld shared cache + libs). Currently only synthetic guests are validated under qemu (test harness), not real userland.

ZOLD ARM is an experimental, GPL-3.0-or-later project that aims to run compatible iOS ARM64 userland components on Android/Linux ARM64 **without root and without CPU emulation**. Android remains the host OS.

This repository contains two components:

- `zold-arm-ikernel/` — a Rust prototype of the compatibility runtime (intended to replace the role of XNU for the guest userland).
- `zold-ios-arm/` — an Android (Kotlin) control app that can start/stop a foreground service and show logs/metrics UI.

## What works today (real)

- **Mach-O parser + loader (`src/loader/`)**: validates Mach-O 64 LE/BE headers, load commands, segments/sections, extracts the entry point; `load_into_memory` maps each segment into the guest address space with real `mmap`/`mprotect` and copies the file data (bounds-checked, unit-tested).
- **ARM64 guest execution (`runtime/arch/`, `runtime/mod.rs`)**: a trampoline enters guest code natively; guest `svc #0x80` is patched to `brk #0x80` and a SIGILL/SIGTRAP handler modifies the `ucontext` and returns, dispatching the syscall from the host. `exit` is detected and returns the exit code. **Validated under qemu-aarch64**: a synthetic guest that does `write` + `exit` runs and exits with code 0, and the initial stack (argc/argv/envp/auxv, `AT_PAGESZ`, `AT_ENTRY`, `AT_RANDOM`, `AT_EXECFN`, `AT_UID`) is built by `runtime/initial_stack.rs`.
- **Memory-syscall guest test (`examples/mem_guest.s` + `examples/gen_mem_macho.rs`)**: a guest that mmaps, writes, `mprotect`s to READ, reads back, `munmap`s, and grows/shrinks the `brk` prints `MEMOK` and exits 0 — validated under qemu-aarch64.
- **BSD + memory syscalls (`darwin/bsd.rs`)**: scalar/fd BSD syscalls — `exit`, `read`, `write`, `close`, `open` (Darwin→Linux flag translation), `lseek`, `access`, `unlink`, `mkdir`, `symlink`, `readlink`, `dup`, `dup2`, `pipe`, `fcntl` (`F_DUPFD`/`F_GETFD`/`F_SETFD`), `ioctl` (`TIOCGWINSZ`), `getuid`/`geteuid`/`getgid`/`getegid`/`getppid`, and `gettimeofday` — plus guest-memory `mmap`/`munmap`/`mprotect`/`madvise`/`msync`/`mincore` and a runtime `brk` extension. Unsupported syscalls return `-ENOSYS` explicitly (no simulation). **`examples/bsd_guest.s` + `examples/gen_guest_macho.rs` exercise the scalar/fd surface end-to-end under qemu-aarch64 and print `BSDOK` with exit code 0 (verified 3/3 runs, including re-execution with `EEXIST` on `mkdir`).**
- **Guest memory (`src/memory/guest.rs`)**: a split/merge region allocator over a 4 GB ARM64 space (base 0x100000000) with real `mmap`/`munmap`/`mprotect`, anonymous/file mappings, partial `munmap`/`mprotect` (with rollback), bounded `read`/`write`, and a `brk` extension — not a `Vec`.
- **JNI bridge (`src/jni/mod.rs`)**: 7 exports (`nativeCreateRuntime`, `nativeLoadMachO`, `nativeInitRuntime`, `nativeSetupGuest`, `nativeRunGuestIteration`, `nativeGetLog`, `nativeDestroyRuntime`), matching the Kotlin declarations.
- **Android app (`zold-ios-arm/`)**: prefers `assets/mem_guest.bin` (the memory-syscall test, falling back to `test_guest.bin`), runs the guest on a background thread (no main-thread ANR), with stop/timeout guards, and logs to logcat. The `.so` and debug APK are rebuilt with the memory syscalls; **physical-device validation is pending** (the last reported crash was a JNI name mismatch — fixed in this build).
- **Graphics backend selection (`graphics/`)**: selects Vulkan → OpenGL ES → CPU fallback; `supports_metal()` is always `false`; no rendering.
- **Metrics (`monitor.rs`)**: trap/syscall/memory counters wired into the runtime.
- **Tests**: 59 pass on the host (58 unit tests in `src/`, plus `tests/open_flags.rs`, which isolates the Darwin→Linux `open` flag translation and O_CREAT/O_TRUNC/O_EXCL behavior in its own process to avoid host address-space collisions with the memory tests).

## What does NOT work (honest limitations)

- **No real iOS userland yet.** The target is real iOS 16 userland + an app/process natively on a future Android device; that needs dyld + the dyld shared cache, the ObjC runtime, Apple frameworks, Mach IPC, and many more syscalls — none implemented. Currently only small synthetic Mach-O binaries with `write`/`exit` and the BSD syscalls listed above are executed.
- **No dyld / shared cache / frameworks / fwprep.** Documented only; the repo includes no Apple code.
- **Syscall coverage is partial.** Unsupported syscalls return `-ENOSYS`; the implemented scalar/fd set is listed above, with no threads/multiprocess and no guest-delivered signals beyond the trap handler. `brk` is a runtime extension (XNU has no `brk`; 17/69/214 are nosys), `madvise` validates but does not apply reclaim policies, `msync` is a no-op for private/anonymous mappings, `mlock`/`munlock`/`mlockall`/`munlockall` return `ENOSYS`, and `gettimeofday` does not emulate `mach_absolute_time` (returns 0).
- **No graphics/Apple API translation.** `supports_metal()` is `false`; no rendering.
- **No physical-device validation in this environment.** The APK builds and the guest path is validated in qemu-aarch64, but the Moto G35 test still needs a real device/logcat. The previously reported crash was a JNI export-name mismatch (now fixed), which still needs on-device confirmation.
- **No seccomp/userfaultfd wiring.** Traps use the `brk`/SIGILL+SIGTRAP trampoline instead.
- **No fwprep/userland preparation.** You must obtain Apple firmware/userland legally yourself; this repo does not include Apple code.

**Current prototype milestone (synthetic guests):** small self-contained ARM64 Mach-Os load and run under qemu-aarch64 and exit 0 — `write`+`exit`, the memory-syscall guest (`MEMOK`: mmap/mprotect/munmap/brk), and the BSD syscall guest (`BSDOK`: initial stack/auxv, identity, gettimeofday, open flags, symlink/readlink, mkdir, pipe/dup/dup2/fcntl, ioctl). The next milestone is **real iOS 16 userland + app/process** natively on a future Android device; iOS 26/27 later via versioning/plugins. Real iOS apps (SpringBoard etc.) remain a much larger effort.

## Build

See [`BUILD.md`](BUILD.md) for build instructions.

Quick check (runtime prototype):

```bash
cd zold-arm-ikernel
cargo test
cargo build
```

Android APK (requires Android SDK/NDK):

```bash
cd zold-ios-arm
echo 'sdk.dir=/path/to/Android/Sdk' > local.properties
./gradlew assembleDebug
```

## Repository layout

```
zold-arm-ikernel/   # Rust runtime prototype (parser, stubs, runtime scaffolding)
zold-ios-arm/       # Android control app (Kotlin)
MANUAL.md           # Project specification / constraints
BUILD.md            # Build instructions
STATUS.md           # Honest implementation status
```

## Legal / license

- Code in this repository is licensed **GPL-3.0-or-later** (see `LICENSE`).
- This project does **not** include Apple firmware, binaries, libraries, or source code (XNU, dyld, libdispatch, CoreFoundation, etc.). Users must obtain any iOS userland legally and respect Apple’s terms.
- Architecture reference: [iDroid](https://github.com/tiann/iDroid) (GPL-3.0).

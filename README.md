# ZOLD ARM — iOS on Android Compatibility Runtime (experimental)

**Status: early prototype. A synthetic ARM64 guest runs under qemu-aarch64; real iOS userland is not supported.**

ZOLD ARM is an experimental, GPL-3.0-or-later project that aims to run compatible iOS ARM64 userland components on Android/Linux ARM64 **without root and without CPU emulation**. Android remains the host OS.

This repository contains two components:

- `zold-arm-ikernel/` — a Rust prototype of the compatibility runtime (intended to replace the role of XNU for the guest userland).
- `zold-ios-arm/` — an Android (Kotlin) control app that can start/stop a foreground service and show logs/metrics UI.

## What works today (real)

- **Mach-O parser + loader (`src/loader/`)**: validates Mach-O 64 LE/BE headers, load commands, segments/sections, extracts the entry point; `load_into_memory` maps each segment into the guest address space with real `mmap`/`mprotect` and copies the file data (bounds-checked, unit-tested).
- **ARM64 guest execution (`runtime/arch/`, `runtime/mod.rs`)**: a trampoline enters guest code natively; guest `svc #0x80` is patched to `brk #0x80` and a SIGILL/SIGTRAP handler modifies the `ucontext` and returns, dispatching the syscall from the host. `exit` is detected and returns the exit code. **Validated under qemu-aarch64**: a synthetic guest that does `write` + `exit` runs and exits with code 0.
- **BSD syscalls (`darwin/bsd.rs`)**: `exit`, `read`, `write`, `close`, `getpid`, `lseek`, `open` are implemented; all others return `-ENOSYS` explicitly (no simulation).
- **Guest memory (`src/memory/guest.rs`)**: real `mmap`/`munmap`/`mprotect` over a 4 GB ARM64 space (base 0x100000000), not a `Vec`.
- **JNI bridge (`src/jni/mod.rs`)**: 7 exports (`nativeCreateRuntime`, `nativeLoadMachO`, `nativeInitRuntime`, `nativeSetupGuest`, `nativeRunGuestIteration`, `nativeGetLog`, `nativeDestroyRuntime`), matching the Kotlin declarations.
- **Android app (`zold-ios-arm/`)**: loads `assets/test_guest.bin`, runs the guest on a background thread (no main-thread ANR), with stop/timeout guards, and logs to logcat. Debug APK builds with the `.so`. **Physical-device validation is pending** (the last reported crash was a JNI name mismatch — fixed in this build).
- **Graphics backend selection (`graphics/`)**: selects Vulkan → OpenGL ES → CPU fallback; `supports_metal()` is always `false`; no rendering.
- **Metrics (`monitor.rs`)**: trap/syscall/memory counters wired into the runtime.
- **Tests**: 36 pass on the host (parser, memory/mmap, runtime, JNI logic, graphics selection, monitor).

## What does NOT work (honest limitations)

- **No real iOS userland.** Running SpringBoard/launchd/Apps needs dyld + the dyld shared cache, the ObjC runtime, Apple frameworks, Mach IPC, and many more syscalls — none implemented. Only small synthetic Mach-O binaries with `write`/`exit` (and a few BSD syscalls) are executed.
- **No dyld / shared cache / frameworks / fwprep.** Documented only; the repo includes no Apple code.
- **Syscall coverage is partial.** Unsupported syscalls return `-ENOSYS`; basic fd handling only, no threads/multiprocess, no guest-delivered signals beyond the trap handler.
- **No graphics/Apple API translation.** `supports_metal()` is `false`; no rendering.
- **No physical-device validation in this environment.** The APK builds and the guest path is validated in qemu-aarch64, but the Moto G35 test still needs a real device/logcat. The previously reported crash was a JNI export-name mismatch (now fixed), which still needs on-device confirmation.
- **No seccomp/userfaultfd wiring.** Traps use the `brk`/SIGILL+SIGTRAP trampoline instead.
- **No fwprep/userland preparation.** You must obtain Apple firmware/userland legally yourself; this repo does not include Apple code.

**Realistic milestone achieved (prototype):** a small, self-contained ARM64 Mach-O that does `write` + `exit` loads, runs natively, and exits with code 0 — validated under qemu-aarch64. Real iOS apps (SpringBoard etc.) remain a much larger effort.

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

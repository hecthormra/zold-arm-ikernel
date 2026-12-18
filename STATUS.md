# ZOLD ARM — Implementation status (honest)

This file describes what is actually implemented in the code today, vs. what is only scaffolded. The MANUAL.md roadmap stages are **not** "done" in the sense of a working iOS runtime; they reflect incremental prototypes.

## Summary

| Area | State | Notes |
|---|---|---|
| Mach-O parser/loader | **implemented (read/validate/load)** | Parses headers, load commands, segments/sections, dylibs; bounds-checked. `load_into_memory` maps segments into guest memory with real `mmap`/`mprotect` and copies data. Does **not** resolve symbols, do lazy binding, or run dyld. |
| Runtime loop | **prototype (validated in qemu)** | ARM64 trampoline enters guest code natively; `svc #0x80` patched to `brk #0x80`, SIGILL/SIGTRAP handler modifies `ucontext` and returns; `exit` detected. A synthetic `write`+`exit` guest runs and exits 0 under qemu-aarch64. On Android the handler uses the **typed bionic `ucontext_t`** (`uc_mcontext` at 0xA8) instead of glibc-style offset heuristics, so the trap is resumed correctly on device. **Not validated on a physical Android device yet.** |
| Trap dispatch | **prototype** | Routes by syscall number; unknown -> `-ENOSYS`. Trap uses `brk`/SIGILL+SIGTRAP (not seccomp). |
| BSD syscalls | **partial** | `exit`, `read`, `write`, `close`, `getpid`, `lseek`, `open`, memory `mmap`/`munmap`/`mprotect`/`madvise`/`msync`/`mincore`, and a runtime `brk` extension implemented. All others return `-ENOSYS`. No threads/multiprocess; the `mlock` family returns `ENOSYS`. |
| Mach traps | **stubs** | `mach_reply_port` returns a fixed port; others return `KERN_NOT_SUPPORTED`/noop. No real IPC. |
| Memory / processes | **partial** | `GuestMemory` is a split/merge region allocator with real `mmap`/`munmap`/`mprotect` (4 GB space at 0x100000000), anonymous/file mappings, partial `munmap`/`mprotect` with rollback, bounded `read`/`write`, and a `brk` extension. Single guest process; no fork/exec/thread scheduler. |
| Graphics | **selection only** | Picks Vulkan/GLES/CPU by availability; `supports_metal()` is false; no rendering. |
| Android app | **JNI wired, device validation pending** | 7 JNI exports matching Kotlin symbols; loads `assets/test_guest.bin`; runs guest on a background thread with stop/timeout guards; debug APK builds. Last reported crash was a JNI export-name mismatch (`nativeCreateRuntime` vs `createRuntime`), fixed in this build — needs on-device retest. |
| Metrics | **implemented (wired)** | Counters/timestamps for traps/syscalls/memory; exposed via `nativeGetLog`. |
| Userland prep (fwprep) | **not implemented** | Documented only. No IPSW extraction / dyld shared cache handling. |
| CI / Android packaging | **manual** | No CI workflow; APK/`.so` built locally with the NDK and packaged via jniLibs. |

## What would be needed to run a tiny Mach-O "hello world"

1. Load a Mach-O `__TEXT`/`__DATA` into memory with correct permissions.
2. Set up an initial stack/register state for ARM64.
3. Intercept `svc #0x80` (seccomp/BPF or a signal-based trampoline) and dispatch to the runtime.
4. Implement real `write` (to host fd/log) and `exit` (terminate guest).
5. Return from the trap to guest code.

This is the smallest realistic milestone (comparable to a small "macho-test" that prints and exits). Running real iOS userland (dyld, shared cache, launchd, SpringBoard, frameworks) is a much larger effort.

## Test status

- `zold-arm-ikernel`: `cargo test --lib` passes (51 tests) — parser, allocator/syscalls (mmap/mprotect/munmap/brk/mincore), runtime loop, JNI logic, graphics selection, monitor.
- qemu-aarch64: the synthetic `write`+`exit` guest exits 0; the memory-syscall guest (`examples/mem_guest.s`, built by `examples/gen_mem_macho.rs`) prints MEMOK and exits 0, exercising mmap/mprotect/munmap/brk.
- Android: `cargo build --target aarch64-linux-android --release` and `./gradlew assembleDebug` succeed; the APK contains the `.so` with all 7 `native*` JNI symbols and `assets/mem_guest.bin` (fallback `assets/test_guest.bin`). The app prefers `mem_guest.bin`.
- Physical Android device: **not tested in this environment** (VM without a device/logcat). The previously reported crash was a JNI export-name mismatch; fixed in this build, needs a real-device retest.

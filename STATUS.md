# ZOLD ARM — Implementation status (honest)

This file describes what is actually implemented in the code today, vs. what is only scaffolded. The MANUAL.md roadmap stages are **not** "done" in the sense of a working iOS runtime; they reflect incremental prototypes.

## Summary

| Area | State | Notes |
|---|---|---|
| Mach-O parser | **implemented (read/validate)** | Parses headers, load commands, segments/sections, dylibs; bounds-checked; tests pass. Does **not** map segments into memory or resolve symbols. |
| Runtime loop | **placeholder** | `Runtime::run()` is empty. No guest execution. |
| Trap dispatch | **prototype** | Routes by syscall number; unknown -> `-ENOSYS`. No real `svc #0x80` interception (seccomp not wired). |
| BSD syscalls | **stubs** | `getpid` returns 0, `exit` returns 0. `write/read/open/close/mmap/lseek/fcntl` return `-ENOSYS`. No fd table, no user-memory access. |
| Mach traps | **stubs** | `mach_reply_port` returns a fixed port; others return `KERN_NOT_SUPPORTED`/noop. No real IPC. |
| Memory / processes | **scaffold** | In-memory bookkeeping only; no real process creation, no ELF/Mach-O loading into an address space. |
| Graphics | **selection only** | Picks Vulkan/GLES/CPU by availability; no rendering, no Metal/API translation. |
| Android app | **UI prototype** | Starts/stops a foreground service and shows logs. No JNI/native ikernel integration; does not execute the runtime. |
| Metrics | **implemented (in-process)** | Counters/timestamps for traps/syscalls/memory; exposed in-process, not wired to real guest activity. |
| Userland prep (fwprep) | **not implemented** | Documented only. No IPSW extraction / dyld shared cache handling. |
| CI / Android packaging | **not implemented** | No CI workflow; no NDK/cargo-ndk packaging into the APK. |

## What would be needed to run a tiny Mach-O "hello world"

1. Load a Mach-O `__TEXT`/`__DATA` into memory with correct permissions.
2. Set up an initial stack/register state for ARM64.
3. Intercept `svc #0x80` (seccomp/BPF or a signal-based trampoline) and dispatch to the runtime.
4. Implement real `write` (to host fd/log) and `exit` (terminate guest).
5. Return from the trap to guest code.

This is the smallest realistic milestone (comparable to a small "macho-test" that prints and exits). Running real iOS userland (dyld, shared cache, launchd, SpringBoard, frameworks) is a much larger effort.

## Test status

- `zold-arm-ikernel`: `cargo test` passes (26 tests) — covers parser, dispatcher, graphics selection, monitor.
- `zold-ios-arm`: Gradle project configured (AGP 8.7.3, compileSdk 35); APK build requires a local Android SDK/NDK.

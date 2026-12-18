# ZOLD ARM — iOS on Android Compatibility Runtime (experimental)

**Status: early prototype / scaffold. Not able to run iOS userland yet.**

ZOLD ARM is an experimental, GPL-3.0-or-later project that aims to run compatible iOS ARM64 userland components on Android/Linux ARM64 **without root and without CPU emulation**. Android remains the host OS.

This repository contains two components:

- `zold-arm-ikernel/` — a Rust prototype of the compatibility runtime (intended to replace the role of XNU for the guest userland).
- `zold-ios-arm/` — an Android (Kotlin) control app that can start/stop a foreground service and show logs/metrics UI.

## What works today (real)

- **Mach-O parser (`zold-arm-ikernel/src/loader/`)**: validates Mach-O 64 LE/BE headers, load commands, segments/sections, and extracts basic metadata (entry point, dylibs). Includes bounds checking and unit tests.
- **Trap dispatcher prototype (`runtime/trap.rs`)**: routes syscall numbers to a BSD stub and a Mach stub; unknown syscalls return `-ENOSYS` (38).
- **BSD/Mach stubs (`darwin/bsd.rs`, `darwin/mach.rs`)**: only a few trivial calls return success (`getpid` returns a fixed pid, `exit` is acknowledged). `write/read/open/mmap/...` currently return `-ENOSYS` (no real guest memory/FD table yet).
- **Runtime scaffolding (`runtime/`, `process/`, `memory/`, `monitor.rs`)**: in-memory structures for guest process tracking, shared arena, and metrics counters. No real process creation or code execution.
- **Graphics backend selection (`graphics/`)**: selects Vulkan → OpenGL ES → CPU fallback based on compile-time features/runtime checks. No rendering/translation of Apple graphics APIs.
- **Android app (`zold-ios-arm/`)**: UI, log list, and a foreground service that logs start/stop. **It does not load or execute the ikernel binary yet** (JNI/native integration is not implemented).
- **Tests**: `cargo test` passes (parser + dispatcher + graphics selection + monitor).

## What does NOT work (honest limitations)

- **No iOS binaries can be executed yet.** `Runtime::run()` is a placeholder; there is no Mach-O loader into memory, no `svc #0x80` interception, no signal/exception handling, and no thread scheduler.
- **No dyld / no shared cache / no frameworks.** Running real iOS userland requires dyld, the dyld shared cache, ObjC runtime, and many Apple frameworks — none of which are included or implemented.
- **No seccomp trapping.** The design intends to intercept guest `svc #0x80` (see iDroid), but seccomp/userfaultfd wiring is not implemented.
- **No JNI bridge.** The Android app does not package or invoke the Rust binary.
- **No Metal / no graphics translation.** `supports_metal()` is always `false`.
- **No fwprep/userland preparation.** You must obtain Apple firmware/userland legally yourself; this repo does not include Apple code.

**Realistic near-term goal:** load and run very small, self-contained ARM64 Mach-O test binaries (like a "hello" that issues a `write`/`exit` syscall) — not SpringBoard/iOS.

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

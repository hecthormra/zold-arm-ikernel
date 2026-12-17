// SPDX-License-Identifier: GPL-3.0-or-later

//! zold-arm-ikernel — runtime e camada de compatibilidade iOS sobre Android ARM64.
//! Módulos independentes: loader, darwin, bsd, mach, runtime, memory, process, graphics, android.

pub mod loader;
pub mod darwin;
pub mod bsd;
pub mod mach;
pub mod runtime;
pub mod memory;
pub mod process;
pub mod graphics;
pub mod android;

#[cfg(test)]
mod compat;

// SPDX-License-Identifier: GPL-3.0-or-later

//! Manipulação de sinais para interceptar syscalls do guest.
//! Estratégia: patch `svc #0x80` -> `brk #0x80` e tratar SIGTRAP.
//! Implementação real em `runtime/arch`; este módulo apenas reexporta.

pub use crate::runtime::arch::{
    install_sigtrap_handler, patch_svc_to_brk,
};

// Nome mantido para compatibilidade com código existente
pub use crate::runtime::arch::install_sigtrap_handler as setup_sigtrap_handler;
pub use crate::runtime::arch::patch_svc_to_brk as patch_all_executable_segments;

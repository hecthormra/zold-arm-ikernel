// SPDX-License-Identifier: GPL-3.0-or-later

//! Interfaces POSIX/BSD.
//! Chamadas de sistema BSD, sysctl, proc_info, etc.
//! (modelado após `kernel/bsd*.cpp` do iDroid).

pub struct Bsd {
    // Placeholder da etapa 6.
}

impl Bsd {
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for Bsd {
    fn default() -> Self {
        Self::new()
    }
}

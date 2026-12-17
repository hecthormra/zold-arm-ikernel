// SPDX-License-Identifier: GPL-3.0-or-later

//! Integração com o sistema hospedeiro Android.
//! APIs públicas do Android, sem root, sem desativar SELinux.

pub struct Android;

impl Android {
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for Android {
    fn default() -> Self {
        Self::new()
    }
}

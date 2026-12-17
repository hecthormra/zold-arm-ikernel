// SPDX-License-Identifier: GPL-3.0-or-later

//! Traps Mach e IPC.
//! Modelado após `kernel/mach.cpp`, `kernel/ipc.cpp`, `kernel/mig.cpp` do iDroid.
//! Apenas stubs; implementação completa nas etapas seguintes.

/// Números de trap Mach (arm64 Darwin, aproximados de XNU).
pub const MACH_MSG_TRAP: u64 = 0;
pub const PORT_ALLOCATE: u64 = 1;
pub const PORT_DEALLOCATE: u64 = 2;
pub const PORT_SET_MEMBER: u64 = 3;
pub const PORT_REQUEST_NOTIFICATION: u64 = 4;
pub const PORT_NAMES: u64 = 5;
pub const PORT_RIGHTS: u64 = 6;
pub const PORT_TYPE: u64 = 7;

pub struct Mach;

impl Mach {
    pub fn new() -> Self {
        Self
    }

    pub fn trap(&self, number: u64, args: [u64; 6]) -> u64 {
        match number {
            MACH_MSG_TRAP => self.mach_msg_trap(args),
            PORT_ALLOCATE => -38i64 as u64,
            PORT_DEALLOCATE => -38i64 as u64,
            PORT_SET_MEMBER => -38i64 as u64,
            PORT_REQUEST_NOTIFICATION => -38i64 as u64,
            PORT_NAMES => -38i64 as u64,
            PORT_RIGHTS => -38i64 as u64,
            PORT_TYPE => -38i64 as u64,
            _ => -38i64 as u64,
        }
    }

    fn mach_msg_trap(&self, _args: [u64; 6]) -> u64 {
        -38i64 as u64
    }
}

impl Default for Mach {
    fn default() -> Self {
        Self::new()
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

//! Chamadas de sistema BSD/POSIX.
//! Modelado após `kernel/bsd*.cpp` do iDroid.
//! Apenas syscalls triviais estão implementados; o restante retorna ENOSYS.

/// Números de syscall BSD (arm64 Darwin, aproximados de XNU).
pub const SYS_EXIT: u64 = 1;
pub const SYS_READ: u64 = 3;
pub const SYS_WRITE: u64 = 4;
pub const SYS_OPEN: u64 = 5;
pub const SYS_CLOSE: u64 = 6;
pub const SYS_GETPID: u64 = 20;
pub const SYS_FCNTL: u64 = 52;
pub const SYS_MMAP: u64 = 90;
pub const SYS_LSEEK: u64 = 94;

pub struct Bsd;

impl Bsd {
    pub fn new() -> Self {
        Self
    }

    pub fn syscall(&self, number: u64, args: [u64; 6]) -> u64 {
        match number {
            SYS_EXIT => self.sys_exit(args[0] as i32),
            SYS_READ => self.sys_read(args[0] as i32, args[1] as *mut u8, args[2] as usize),
            SYS_WRITE => self.sys_write(args[0] as i32, args[1] as *const u8, args[2] as usize),
            SYS_CLOSE => self.sys_close(args[0] as i32),
            SYS_GETPID => self.sys_getpid(),
            SYS_FCNTL => -38i64 as u64,
            SYS_MMAP => -38i64 as u64,
            SYS_LSEEK => -38i64 as u64,
            SYS_OPEN => -38i64 as u64,
            _ => -38i64 as u64,
        }
    }

    fn sys_exit(&self, _code: i32) -> u64 {
        0
    }

    fn sys_read(&self, _fd: i32, _buf: *mut u8, _nbyte: usize) -> u64 {
        -38i64 as u64
    }

    fn sys_write(&self, _fd: i32, _buf: *const u8, _nbyte: usize) -> u64 {
        -38i64 as u64
    }

    fn sys_close(&self, _fd: i32) -> u64 {
        -38i64 as u64
    }

    fn sys_getpid(&self) -> u64 {
        0
    }
}

impl Default for Bsd {
    fn default() -> Self {
        Self::new()
    }
}

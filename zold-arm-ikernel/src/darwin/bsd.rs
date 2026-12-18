// SPDX-License-Identifier: GPL-3.0-or-later

//! Chamadas de sistema BSD/POSIX com acesso à memória do guest.
//! Modelado após `kernel/bsd*.cpp` do iDroid.

use crate::memory::guest::{GuestMemory, GuestMemError};
use parking_lot::Mutex;
use std::collections::HashMap;

/// Obtém o valor de errno de forma portável (Linux/Android).
#[inline]
fn get_errno() -> i32 {
    #[cfg(target_os = "android")]
    {
        unsafe { *libc::__errno() }
    }
    #[cfg(not(target_os = "android"))]
    {
        unsafe { *libc::__errno_location() }
    }
}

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
pub const SYS_MUNMAP: u64 = 73;
pub const SYS_IOCTL: u64 = 54;

/// Tabela de file descriptors do guest (simplificada).
#[derive(Default)]
struct FdTable {
    // Mapeia fd do guest -> fd do host
    // 0=stdin, 1=stdout, 2=stderr são fixos
    entries: HashMap<i32, i32>,
}

impl FdTable {
    fn new() -> Self {
        let mut t = Self::default();
        // Preencher stdio padrão
        t.entries.insert(0, 0); // stdin
        t.entries.insert(1, 1); // stdout
        t.entries.insert(2, 2); // stderr
        t
    }

    fn get(&self, fd: i32) -> Option<i32> {
        self.entries.get(&fd).copied()
    }

    fn alloc(&mut self, host_fd: i32) -> i32 {
        let mut fd = 3;
        while self.entries.contains_key(&fd) {
            fd += 1;
        }
        self.entries.insert(fd, host_fd);
        fd
    }

    fn free(&mut self, fd: i32) -> bool {
        self.entries.remove(&fd).is_some()
    }
}

/// Subsistema BSD com acesso à memória do guest.
pub struct Bsd {
    fd_table: Mutex<FdTable>,
    next_pid: u64,
}

impl Bsd {
    pub fn new() -> Self {
        Self {
            fd_table: Mutex::new(FdTable::new()),
            next_pid: 1,
        }
    }

    /// Executa syscall BSD com acesso à memória do guest.
    pub fn syscall(&self, mem: &GuestMemory, number: u64, args: [u64; 6]) -> u64 {
        match number {
            SYS_EXIT => self.sys_exit(args[0] as i32),
            SYS_READ => self.sys_read(mem, args[0] as i32, args[1], args[2] as usize),
            SYS_WRITE => self.sys_write(mem, args[0] as i32, args[1], args[2] as usize),
            SYS_OPEN => self.sys_open(mem, args[0], args[1] as i32, args[2] as u32),
            SYS_CLOSE => self.sys_close(args[0] as i32),
            SYS_GETPID => self.sys_getpid(),
            SYS_LSEEK => self.sys_lseek(args[0] as i32, args[1] as i64, args[2] as i32),
            SYS_FCNTL => -38i64 as u64,
            SYS_MMAP => -38i64 as u64,
            SYS_MUNMAP => -38i64 as u64,
            SYS_IOCTL => -38i64 as u64,
            _ => -38i64 as u64,
        }
    }

    fn sys_exit(&self, code: i32) -> u64 {
        // Em um runtime real, isso terminaria o processo guest.
        // Por enquanto, retorna código de saída codificado.
        (code as u64) << 32 // Convenção: exit code nos bits altos
    }

    fn sys_read(&self, mem: &GuestMemory, fd: i32, buf_addr: u64, nbyte: usize) -> u64 {
        let host_fd = {
            let table = self.fd_table.lock();
            match table.get(fd) {
                Some(h) => h,
                None => return -9i64 as u64, // EBADF
            }
        };

        // Alocar buffer temporário
        let mut buf = vec![0u8; nbyte];
        let n = unsafe { libc::read(host_fd, buf.as_mut_ptr() as *mut libc::c_void, nbyte) };
        if n < 0 {
            return get_errno() as u64;
        }

        // Copiar para memória do guest
        if let Err(_e) = mem.write(buf_addr, &buf[..n as usize]) {
            return -14i64 as u64; // EFAULT
        }

        n as u64
    }

    fn sys_write(&self, mem: &GuestMemory, fd: i32, buf_addr: u64, nbyte: usize) -> u64 {
        let host_fd = {
            let table = self.fd_table.lock();
            match table.get(fd) {
                Some(h) => h,
                None => return -9i64 as u64, // EBADF
            }
        };

        // Ler da memória do guest
        let mut buf = vec![0u8; nbyte];
        if let Err(_e) = mem.read(buf_addr, &mut buf) {
            return -14i64 as u64; // EFAULT
        }

        let n = unsafe { libc::write(host_fd, buf.as_ptr() as *const libc::c_void, nbyte) };
        if n < 0 {
            return get_errno() as u64;
        }

        n as u64
    }

    fn sys_open(&self, mem: &GuestMemory, path_addr: u64, flags: i32, mode: u32) -> u64 {
        // Ler path da memória do guest
        let path = match self.read_guest_cstring(mem, path_addr) {
            Ok(p) => p,
            Err(_) => return -14i64 as u64, // EFAULT
        };

        let fd = unsafe { libc::open(path.as_ptr() as *const libc::c_char, flags, mode) };
        if fd < 0 {
            return get_errno() as u64;
        }

        // Alocar fd do guest na tabela
        let mut table = self.fd_table.lock();
        let guest_fd = table.alloc(fd);
        guest_fd as u64
    }

    fn sys_close(&self, fd: i32) -> u64 {
        let host_fd = {
            let mut table = self.fd_table.lock();
            match table.get(fd) {
                Some(h) => h,
                None => return -9i64 as u64, // EBADF
            }
        };

        let ret = unsafe { libc::close(host_fd) };
        if ret < 0 {
            return get_errno() as u64;
        }

        // Remover da tabela
        let mut table = self.fd_table.lock();
        table.free(fd);

        0
    }

    fn sys_getpid(&self) -> u64 {
        self.next_pid
    }

    fn sys_lseek(&self, fd: i32, offset: i64, whence: i32) -> u64 {
        let host_fd = {
            let table = self.fd_table.lock();
            match table.get(fd) {
                Some(h) => h,
                None => return -9i64 as u64, // EBADF
            }
        };

        let ret = unsafe { libc::lseek(host_fd, offset, whence) };
        if ret < 0 {
            return get_errno() as u64;
        }

        ret as u64
    }

    fn read_guest_cstring(&self, mem: &GuestMemory, addr: u64) -> Result<String, GuestMemError> {
        let mut result = String::new();
        let mut addr = addr;
        loop {
            let byte = mem.read_u8(addr)?;
            if byte == 0 {
                break;
            }
            result.push(byte as char);
            addr += 1;
        }
        Ok(result)
    }
}

impl Default for Bsd {
    fn default() -> Self {
        Self::new()
    }
}

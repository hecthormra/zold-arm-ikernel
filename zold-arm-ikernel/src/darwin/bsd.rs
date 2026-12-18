// SPDX-License-Identifier: GPL-3.0-or-later

//! Chamadas de sistema BSD/POSIX com acesso à memória do guest.
//! Modelado após `kernel/bsd*.cpp` do iDroid.

use crate::memory::guest::{GuestMemory, GuestMemError};
use parking_lot::Mutex;
use std::collections::HashMap;

/// Obtém o valor de errno de forma portável (Linux/Android).
#[inline]
fn get_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(1)
}

/// Números de syscall BSD arm64 Darwin (XNU), conforme `bsd/kern/syscalls.master`.
/// Note: estes NÃO são números de Linux ARM64 (onde mmap=9, munmap=215 etc.).
pub const SYS_EXIT: u64 = 1;
pub const SYS_READ: u64 = 3;
pub const SYS_WRITE: u64 = 4;
pub const SYS_OPEN: u64 = 5;
pub const SYS_CLOSE: u64 = 6;
pub const SYS_GETPID: u64 = 20;
pub const SYS_IOCTL: u64 = 54;
pub const SYS_MSYNC: u64 = 65;
pub const SYS_MUNMAP: u64 = 73;
pub const SYS_MPROTECT: u64 = 74;
pub const SYS_MADVISE: u64 = 75;
pub const SYS_MINCORE: u64 = 78;
pub const SYS_FCNTL: u64 = 92;
pub const SYS_MMAP: u64 = 197;
pub const SYS_LSEEK: u64 = 199;
pub const SYS_MLOCK: u64 = 203;
pub const SYS_MUNLOCK: u64 = 204;
pub const SYS_MLOCKALL: u64 = 324;
pub const SYS_MUNLOCKALL: u64 = 325;
/// Extensão do runtime: XNU moderno não tem brk (17/69/214 são nosys).
/// Mantida para convidados simples; não faz parte do ABI Darwin.
pub const SYS_BRK: u64 = 214;

/// Flags mmap do Darwin arm64 (relevantes para este runtime).
const MAP_FIXED: u64 = 0x10;
const MAP_ANON: u64 = 0x1000;
const MAP_PRIVATE: u64 = 0x2;
const PAGE_SIZE: u64 = 4096;

/// Converte errno positivo para o valor retornado por syscall (negativo).
fn errno_ret(code: i32) -> u64 {
    (-(code as i64)) as u64
}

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
            SYS_FCNTL => -38i64 as u64, // ENOSYS
            SYS_MMAP => self.sys_mmap(mem, args[0], args[1], args[2], args[3], args[4], args[5]),
            SYS_MUNMAP => match mem.unmap(args[0], args[1]) {
                Ok(()) => 0,
                Err(e) => errno_ret(e.errno()),
            },
            SYS_MPROTECT => match mem.protect(args[0], args[1], args[2] as u32) {
                Ok(()) => 0,
                Err(e) => errno_ret(e.errno()),
            },
            SYS_MADVISE => self.sys_madvise(mem, args[0], args[1]),
            SYS_MSYNC => self.sys_msync(mem, args[0], args[1]),
            SYS_MINCORE => self.sys_mincore(mem, args[0], args[1], args[2]),
            SYS_BRK => match mem.sys_brk(args[0]) {
                Ok(v) => v,
                Err(e) => errno_ret(e.errno()),
            },
            SYS_MLOCK | SYS_MUNLOCK | SYS_MLOCKALL | SYS_MUNLOCKALL => -38i64 as u64, // ENOSYS
            SYS_IOCTL => -38i64 as u64,
            _ => -38i64 as u64,
        }
    }

    fn sys_exit(&self, _code: i32) -> u64 {
        // O runtime intercepta SYS_EXIT antes e devolve o código de saída.
        // Este retorno é apenas para chamadas diretas a Bsd::syscall.
        0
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
            return errno_ret(get_errno());
        }

        // Copiar para memória do guest
        if let Err(_) = mem.write(buf_addr, &buf[..n as usize]) {
            return errno_ret(libc::EFAULT);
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
            return errno_ret(get_errno());
        }

        n as u64
    }

    fn sys_open(&self, mem: &GuestMemory, path_addr: u64, flags: i32, mode: u32) -> u64 {
        // Ler path da memória do guest
        let path = match self.read_guest_cstring(mem, path_addr) {
            Ok(p) => p,
            Err(_) => return errno_ret(libc::EFAULT),
        };

        let fd = unsafe { libc::open(path.as_ptr() as *const libc::c_char, flags, mode) };
        if fd < 0 {
            return errno_ret(get_errno());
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
            return errno_ret(get_errno());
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
            return errno_ret(get_errno());
        }

        ret as u64
    }

    /// Obtém o fd hospedeiro correspondente a um fd do guest.
    pub fn host_fd(&self, fd: i32) -> Option<i32> {
        self.fd_table.lock().get(fd)
    }

    /// mmap(2) Darwin arm64: addr, len, prot, flags, fd, offset.
    /// MAP_ANON ignora fd/offset; file mappings são MAP_PRIVATE (copy-on-write).
    fn sys_mmap(
        &self,
        mem: &GuestMemory,
        addr: u64,
        len: u64,
        prot_raw: u64,
        flags: u64,
        fd: u64,
        offset: u64,
    ) -> u64 {
        let Ok(prot) = u32::try_from(prot_raw) else {
            return errno_ret(libc::EINVAL);
        };
        if len == 0 {
            return errno_ret(libc::EINVAL);
        }
        let fixed = flags & MAP_FIXED != 0;
        let anon = flags & MAP_ANON != 0 || fd == u64::MAX;
        if anon {
            return match if fixed {
                mem.map_anon_fixed(addr, len, prot)
            } else {
                mem.map_anon(len, prot, addr)
            } {
                Ok(base) => base,
                Err(e) => errno_ret(e.errno()),
            };
        }

        let fd = i32::try_from(fd).unwrap_or(i32::MAX);
        let host_fd = match self.host_fd(fd) {
            Some(h) => h,
            None => return errno_ret(libc::EBADF),
        };
        let offset = i64::try_from(offset).unwrap_or(-1);
        match mem.map_file(addr, len, prot, host_fd, offset, fixed) {
            Ok(base) => base,
            Err(e) => errno_ret(e.errno()),
        }
    }

    /// madvise: o runtime não aplica políticas de reclaim; valida o range e
    /// retorna 0. MADV_DONTNEED etc. ficam para uma futura versão.
    fn sys_madvise(&self, mem: &GuestMemory, addr: u64, len: u64) -> u64 {
        if len == 0 {
            return errno_ret(libc::EINVAL);
        }
        if !mem.is_range_mapped(addr, len) {
            return errno_ret(libc::ENOMEM);
        }
        0
    }

    /// msync: mapeamentos privados/anônimos não têm cache de arquivo para
    /// flush; retorna 0 se o range está mapeado.
    fn sys_msync(&self, mem: &GuestMemory, addr: u64, len: u64) -> u64 {
        if len == 0 {
            return errno_ret(libc::EINVAL);
        }
        if !mem.is_range_mapped(addr, len) {
            return errno_ret(libc::ENOMEM);
        }
        0
    }

    /// mincore: preenche o vec do guest com 1 por página mapeada.
    fn sys_mincore(&self, mem: &GuestMemory, addr: u64, len: u64, vec_addr: u64) -> u64 {
        if len == 0 {
            return errno_ret(libc::EINVAL);
        }
        if !mem.is_range_mapped(addr, len) {
            return errno_ret(libc::ENOMEM);
        }
        let pages = match len.checked_add(PAGE_SIZE - 1) {
            Some(v) => (v / PAGE_SIZE) as usize,
            None => return errno_ret(libc::ENOMEM),
        };
        let vec = vec![1u8; pages];
        if mem.write(vec_addr, &vec).is_err() {
            return errno_ret(libc::EFAULT);
        }
        0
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::guest::{create_default_guest_memory, PROT_READ, PROT_WRITE};

    const BASE: u64 = 0x100000000;

    #[test]
    fn test_mmap_munmap_mprotect() {
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        let bsd = Bsd::new();

        let addr = bsd.syscall(
            &mem,
            SYS_MMAP,
            [0, 0x1000, u64::from(PROT_READ | PROT_WRITE), MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        assert!(addr >= BASE, "mmap retornou {addr:#x}");
        assert!(mem.is_range_mapped(addr, 0x1000));
        assert!(mem.write(addr, b"ok").is_ok());

        assert_eq!(
            bsd.syscall(
                &mem,
                SYS_MPROTECT,
                [addr, 0x1000, u64::from(PROT_READ), 0, 0, 0],
            ),
            0
        );
        assert!(mem.write(addr, b"x").is_err());
        let mut buf = [0u8; 2];
        mem.read(addr, &mut buf).unwrap();
        assert_eq!(&buf, b"ok");

        assert_eq!(bsd.syscall(&mem, SYS_MUNMAP, [addr, 0x1000, 0, 0, 0, 0]), 0);
        let mut b = [0u8];
        assert!(mem.read(addr, &mut b).is_err());
    }

    #[test]
    fn test_mmap_fixed_anonymous() {
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        let bsd = Bsd::new();

        let addr = bsd.syscall(
            &mem,
            SYS_MMAP,
            [BASE, 0x2000, u64::from(PROT_READ | PROT_WRITE), MAP_FIXED | MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        assert_eq!(addr, BASE);
        assert!(mem.write(BASE, b"fixed").is_ok());
    }

    #[test]
    fn test_mmap_allocates_distinct_addresses() {
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        let bsd = Bsd::new();
        let a = bsd.syscall(
            &mem,
            SYS_MMAP,
            [0, 0x1000, u64::from(PROT_READ | PROT_WRITE), MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        let b = bsd.syscall(
            &mem,
            SYS_MMAP,
            [0, 0x1000, u64::from(PROT_READ | PROT_WRITE), MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        assert!(a >= BASE && b >= BASE);
        assert_ne!(a, b);
        assert!(b >= a + 0x1000);
    }

    #[test]
    fn test_mmap_invalid_length() {
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        let bsd = Bsd::new();
        let r = bsd.syscall(
            &mem,
            SYS_MMAP,
            [0, 0, u64::from(PROT_READ | PROT_WRITE), MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        assert_eq!(r, (-(libc::EINVAL as i64)) as u64);
    }

    #[test]
    fn test_mprotect_unmapped_returns_enomem() {
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        let bsd = Bsd::new();
        let r = bsd.syscall(
            &mem,
            SYS_MPROTECT,
            [BASE, 0x1000, u64::from(PROT_READ), 0, 0, 0],
        );
        assert_eq!(r, (-(libc::ENOMEM as i64)) as u64);
    }

    #[test]
    fn test_brk_syscall() {
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        let bsd = Bsd::new();
        mem.init_brk(BASE).unwrap();
        assert_eq!(bsd.syscall(&mem, SYS_BRK, [0, 0, 0, 0, 0, 0]), BASE);
        assert_eq!(bsd.syscall(&mem, SYS_BRK, [BASE + 0x2000, 0, 0, 0, 0, 0]), BASE + 0x2000);
        assert!(mem.write(BASE + 0x1000, b"heap").is_ok());
        assert_eq!(bsd.syscall(&mem, SYS_BRK, [BASE + 0x1000, 0, 0, 0, 0, 0]), BASE + 0x1000);
        assert!(mem.write(BASE + 0x1000, b"x").is_err());
    }

    #[test]
    fn test_mincore_fills_vec() {
        let _lock = crate::memory::guest::memory_test_lock();
        let mem = create_default_guest_memory();
        let bsd = Bsd::new();
        let region = bsd.syscall(
            &mem,
            SYS_MMAP,
            [0, 0x2000, u64::from(PROT_READ | PROT_WRITE), MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        assert!(region >= BASE);
        let vec_addr = bsd.syscall(
            &mem,
            SYS_MMAP,
            [0, 0x1000, u64::from(PROT_READ | PROT_WRITE), MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        assert!(vec_addr >= BASE);
        assert_eq!(
            bsd.syscall(&mem, SYS_MINCORE, [region, 0x2000, vec_addr, 0, 0, 0]),
            0
        );
        let mut vec = [0u8; 2];
        mem.read(vec_addr, &mut vec).unwrap();
        assert_eq!(vec, [1, 1]);
    }

    #[test]
    fn test_syscall_numbers_match_darwin() {
        // Regressão: números antigos de Linux/i386 não valem para arm64 Darwin.
        assert_eq!(SYS_MMAP, 197);
        assert_eq!(SYS_MUNMAP, 73);
        assert_eq!(SYS_MPROTECT, 74);
        assert_eq!(SYS_LSEEK, 199);
        assert_eq!(SYS_FCNTL, 92);
        assert_eq!(SYS_BRK, 214); // extensão, não ABI Darwin
    }
}

impl Default for Bsd {
    fn default() -> Self {
        Self::new()
    }
}

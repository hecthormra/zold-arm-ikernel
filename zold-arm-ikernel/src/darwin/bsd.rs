// SPDX-License-Identifier: GPL-3.0-or-later

//! Chamadas de sistema BSD/POSIX com acesso à memória do guest.
//! Modelado após `kernel/bsd*.cpp` do iDroid.

use crate::memory::guest::{GuestMemory, GuestMemError};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::CString;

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

/// Números BSD arm64 Darwin (XNU syscalls.master) para chamadas escalares/fd.
pub const SYS_UNLINK: u64 = 10;
pub const SYS_GETUID: u64 = 24;
pub const SYS_GETEUID: u64 = 25;
pub const SYS_ACCESS: u64 = 33;
pub const SYS_GETPPID: u64 = 39;
pub const SYS_DUP: u64 = 41;
pub const SYS_PIPE: u64 = 42;
pub const SYS_GETGID: u64 = 47;
pub const SYS_GETEGID: u64 = 43;
pub const SYS_SYMLINK: u64 = 57;
pub const SYS_READLINK: u64 = 58;
pub const SYS_DUP2: u64 = 90;
pub const SYS_GETTIMEOFDAY: u64 = 116;
pub const SYS_TIME: u64 = 131;
pub const SYS_MKDIR: u64 = 136;

/// Página do guest Darwin arm64 (iOS/macOS em ARM64: 16KB).
/// O alocador interno do GuestMemory usa 4KB, mas as syscalls de memória
/// arredondam os intervalos para esta página, que é o que o guest observa.
pub const GUEST_PAGE_SIZE: u64 = 16 * 1024;

/// Arredonda `len` para a página do guest (arredondamento para cima).
fn round_guest_page(len: u64) -> Result<u64, u64> {
    match len.checked_add(GUEST_PAGE_SIZE - 1) {
        Some(v) => Ok(v & !(GUEST_PAGE_SIZE - 1)),
        None => Err(errno_ret(libc::EINVAL)),
    }
}

/// Traduz flags de `open` do ABI Darwin para os flags do host Linux/Android.
/// (O guest usa Darwin; o runtime roda em Linux/Android.) Só os flags comuns
/// são mapeados; outros ficam com o valor do Darwin, que o host pode ignorar.
fn translate_open_flags(darwin: i32) -> i32 {
    let mut host = darwin & 0x3; // O_RDONLY/O_WRONLY/O_RDWR (iguais)
    if darwin & 0x0008 != 0 {
        host |= libc::O_APPEND;
    }
    if darwin & 0x0200 != 0 {
        host |= libc::O_CREAT;
    }
    if darwin & 0x0400 != 0 {
        host |= libc::O_TRUNC;
    }
    if darwin & 0x0800 != 0 {
        host |= libc::O_EXCL;
    }
    if darwin & 0x20000 != 0 {
        host |= libc::O_NOCTTY;
    }
    if darwin & 0x0004 != 0 {
        host |= libc::O_NONBLOCK;
    }
    if darwin & 0x0100000 != 0 {
        host |= libc::O_DIRECTORY;
    }
    if darwin & 0x1000000 != 0 {
        host |= libc::O_CLOEXEC;
    }
    if darwin & 0x00000100 != 0 {
        host |= libc::O_NOFOLLOW;
    }
    host
}

/// Flags mmap do Darwin arm64 (relevantes para este runtime).
const MAP_FIXED: u64 = 0x10;
const MAP_ANON: u64 = 0x1000;
const MAP_PRIVATE: u64 = 0x2;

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

    fn insert(&mut self, fd: i32, host_fd: i32) {
        self.entries.insert(fd, host_fd);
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
            SYS_GETUID => self.sys_getuid(),
            SYS_GETEUID => self.sys_geteuid(),
            SYS_GETGID => self.sys_getgid(),
            SYS_GETEGID => self.sys_getegid(),
            SYS_GETPPID => self.sys_getppid(),
            SYS_ACCESS => self.sys_access(mem, args[0], args[1] as i32),
            SYS_DUP => self.sys_dup(mem, args[0] as i32),
            SYS_DUP2 => self.sys_dup2(mem, args[0] as i32, args[1] as i32),
            SYS_PIPE => self.sys_pipe(mem, args[0]),
            SYS_SYMLINK => self.sys_symlink(mem, args[0], args[1]),
            SYS_READLINK => self.sys_readlink(mem, args[0], args[1], args[2] as i32),
            SYS_UNLINK => self.sys_unlink(mem, args[0]),
            SYS_MKDIR => self.sys_mkdir(mem, args[0], args[1] as i32),
            SYS_GETTIMEOFDAY => self.sys_gettimeofday(mem, args[0], args[1], args[2]),
            SYS_FCNTL => self.sys_fcntl(mem, args[0] as i32, args[1] as i32, args[2] as i64),
            SYS_MMAP => self.sys_mmap(mem, args[0], args[1], args[2], args[3], args[4], args[5]),
            SYS_MUNMAP => {
                let len = match round_guest_page(args[1]) {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                if len == 0 {
                    return errno_ret(libc::EINVAL);
                }
                match mem.unmap(args[0], len) {
                    Ok(()) => 0,
                    Err(e) => errno_ret(e.errno()),
                }
            }
            SYS_MPROTECT => {
                let len = match round_guest_page(args[1]) {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                if len == 0 {
                    return errno_ret(libc::EINVAL);
                }
                match mem.protect(args[0], len, args[2] as u32) {
                    Ok(()) => 0,
                    Err(e) => errno_ret(e.errno()),
                }
            }
            SYS_MADVISE => self.sys_madvise(mem, args[0], args[1]),
            SYS_MSYNC => self.sys_msync(mem, args[0], args[1]),
            SYS_MINCORE => self.sys_mincore(mem, args[0], args[1], args[2]),
            SYS_BRK => match mem.sys_brk(args[0]) {
                Ok(v) => v,
                Err(e) => errno_ret(e.errno()),
            },
            SYS_MLOCK | SYS_MUNLOCK | SYS_MLOCKALL | SYS_MUNLOCKALL => -38i64 as u64, // ENOSYS
            SYS_IOCTL => self.sys_ioctl(mem, args[0] as i32, args[1], args[2]),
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
        // Constrói um CString explicitamente: o buffer do String pode ter
        // lixo apos o comprimento (ex.: reutilizacao de heap), e o libc precisa
        // de um NUL terminador confiavel.
        let cpath = match CString::new(path) {
            Ok(c) => c,
            Err(_) => return errno_ret(libc::EINVAL),
        };

        let fd = unsafe { libc::open(cpath.as_ptr(), translate_open_flags(flags), mode) };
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

    fn guest_host_fd(&self, fd: i32) -> Result<i32, u64> {
        self.fd_table
            .lock()
            .get(fd)
            .ok_or(-9i64 as u64) // EBADF
    }

    /// Lê um C string da memória do guest como `CString` (sem NUL interno).
    fn guest_cstring(&self, mem: &GuestMemory, addr: u64) -> Result<CString, u64> {
        match self.read_guest_cstring(mem, addr) {
            Ok(s) => match CString::new(s) {
                Ok(c) => Ok(c),
                Err(_) => Err(errno_ret(libc::EINVAL)),
            },
            Err(_) => Err(errno_ret(libc::EFAULT)),
        }
    }

    fn sys_getuid(&self) -> u64 {
        (unsafe { libc::getuid() }) as u64
    }
    fn sys_geteuid(&self) -> u64 {
        (unsafe { libc::geteuid() }) as u64
    }
    fn sys_getgid(&self) -> u64 {
        (unsafe { libc::getgid() }) as u64
    }
    fn sys_getegid(&self) -> u64 {
        (unsafe { libc::getegid() }) as u64
    }
    fn sys_getppid(&self) -> u64 {
        // O runtime é o "init" do guest.
        1
    }

    fn sys_access(&self, mem: &GuestMemory, path_addr: u64, flags: i32) -> u64 {
        let path = match self.guest_cstring(mem, path_addr) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let rc = unsafe { libc::access(path.as_ptr(), flags) };
        if rc < 0 {
            errno_ret(get_errno())
        } else {
            0
        }
    }

    fn sys_dup(&self, _mem: &GuestMemory, fd: i32) -> u64 {
        let host_fd = match self.guest_host_fd(fd) {
            Ok(h) => h,
            Err(e) => return e,
        };
        let new_host = unsafe { libc::dup(host_fd) };
        if new_host < 0 {
            return errno_ret(get_errno());
        }
        let guest_fd = self.fd_table.lock().alloc(new_host);
        guest_fd as u64
    }

    fn sys_dup2(&self, _mem: &GuestMemory, from: i32, to: i32) -> u64 {
        if from < 0 || to < 0 {
            return -9i64 as u64; // EBADF
        }
        let host_from = match self.guest_host_fd(from) {
            Ok(h) => h,
            Err(e) => return e,
        };
        let mut table = self.fd_table.lock();
        if let Some(host_to) = table.get(to) {
            // O host mantém o mesmo número de fd; a tabela já aponta para ele.
            let rc = unsafe { libc::dup2(host_from, host_to) };
            if rc < 0 {
                return errno_ret(get_errno());
            }
            0
        } else {
            // Cria uma duplicata no host e mapeia para o fd do guest pedido.
            let new_host = unsafe { libc::dup(host_from) };
            if new_host < 0 {
                return errno_ret(get_errno());
            }
            table.insert(to, new_host);
            0
        }
    }

    fn sys_pipe(&self, mem: &GuestMemory, pipe_addr: u64) -> u64 {
        let mut host_fds = [0i32; 2];
        if unsafe { libc::pipe(host_fds.as_mut_ptr()) } < 0 {
            return errno_ret(get_errno());
        }
        let mut table = self.fd_table.lock();
        let guest_r = table.alloc(host_fds[0]);
        let guest_w = table.alloc(host_fds[1]);
        let mut bytes = Vec::with_capacity(8);
        bytes.extend_from_slice(&guest_r.to_le_bytes());
        bytes.extend_from_slice(&guest_w.to_le_bytes());
        if mem.write(pipe_addr, &bytes).is_err() {
            unsafe {
                libc::close(host_fds[0]);
                libc::close(host_fds[1]);
            }
            table.free(guest_r);
            table.free(guest_w);
            return errno_ret(libc::EFAULT);
        }
        0
    }

    fn sys_fcntl(&self, _mem: &GuestMemory, fd: i32, cmd: i32, arg: i64) -> u64 {
        let host_fd = match self.guest_host_fd(fd) {
            Ok(h) => h,
            Err(e) => return e,
        };
        if cmd == 0 {
            // F_DUPFD: o guest recebe um fd novo (não o fd hospedeiro).
            let new_host = unsafe { libc::fcntl(host_fd, cmd, arg as libc::c_int) };
            if new_host < 0 {
                return errno_ret(get_errno());
            }
            let guest_fd = self.fd_table.lock().alloc(new_host);
            return guest_fd as u64;
        }
        let rc = unsafe { libc::fcntl(host_fd, cmd, arg as libc::c_int) };
        if rc < 0 {
            errno_ret(get_errno())
        } else {
            rc as u64
        }
    }

    fn sys_ioctl(&self, mem: &GuestMemory, fd: i32, request: u64, arg: u64) -> u64 {
        // TIOCGWINSZ no ABI Darwin (arm64). O host Linux/Android usa outro
        // número (0x5413), então traduzimos antes de chamar a libc do host.
        const DARWIN_TIOCGWINSZ: u64 = 0x40087468;
        let host_fd = match self.guest_host_fd(fd) {
            Ok(h) => h,
            Err(e) => return e,
        };
        if request != DARWIN_TIOCGWINSZ {
            return -38i64 as u64; // ENOSYS: outros comandos não emulados
        }
        if arg == 0 {
            return errno_ret(libc::EINVAL);
        }
        let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
        let rc = unsafe {
            libc::ioctl(
                host_fd,
                libc::TIOCGWINSZ,
                &mut ws as *mut libc::winsize as *mut libc::c_void,
            )
        };
        if rc < 0 {
            return errno_ret(get_errno()); // ENOTTY se o fd não é tty
        }
        let mut buf = [0u8; 8];
        buf[0..2].copy_from_slice(&ws.ws_row.to_le_bytes());
        buf[2..4].copy_from_slice(&ws.ws_col.to_le_bytes());
        buf[4..6].copy_from_slice(&ws.ws_xpixel.to_le_bytes());
        buf[6..8].copy_from_slice(&ws.ws_ypixel.to_le_bytes());
        if mem.write(arg, &buf).is_err() {
            return errno_ret(libc::EFAULT);
        }
        0
    }

    fn sys_readlink(
        &self,
        mem: &GuestMemory,
        path_addr: u64,
        buf_addr: u64,
        count: i32,
    ) -> u64 {
        if count < 0 {
            return errno_ret(libc::EINVAL);
        }
        let count = count as usize;
        if count == 0 {
            return 0;
        }
        // Limite prático para evitar alocação descontrolada do host.
        const MAX_READLINK: usize = 1 << 20;
        if count > MAX_READLINK {
            return errno_ret(libc::EINVAL);
        }
        let path = match self.guest_cstring(mem, path_addr) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let mut buf = vec![0u8; count];
        let rc = unsafe { libc::readlink(path.as_ptr(), buf.as_mut_ptr() as *mut libc::c_char, count) };
        if rc < 0 {
            return errno_ret(get_errno());
        }
        let n = rc as usize;
        if mem.write(buf_addr, &buf[..n]).is_err() {
            return errno_ret(libc::EFAULT);
        }
        n as u64
    }

    fn sys_symlink(&self, mem: &GuestMemory, target_addr: u64, link_addr: u64) -> u64 {
        let target = match self.guest_cstring(mem, target_addr) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let link = match self.guest_cstring(mem, link_addr) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let rc = unsafe { libc::symlink(target.as_ptr(), link.as_ptr()) };
        if rc < 0 {
            errno_ret(get_errno())
        } else {
            0
        }
    }

    fn sys_unlink(&self, mem: &GuestMemory, path_addr: u64) -> u64 {
        let path = match self.guest_cstring(mem, path_addr) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let rc = unsafe { libc::unlink(path.as_ptr()) };
        if rc < 0 {
            errno_ret(get_errno())
        } else {
            0
        }
    }

    fn sys_mkdir(&self, mem: &GuestMemory, path_addr: u64, mode: i32) -> u64 {
        let path = match self.guest_cstring(mem, path_addr) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let rc = unsafe { libc::mkdir(path.as_ptr(), mode as libc::mode_t) };
        if rc < 0 {
            errno_ret(get_errno())
        } else {
            0
        }
    }

    fn sys_gettimeofday(&self, mem: &GuestMemory, tp: u64, tzp: u64, mach_abs: u64) -> u64 {
        let mut tv = libc::timeval {
            tv_sec: 0,
            tv_usec: 0,
        };
        let rc = unsafe { libc::gettimeofday(&mut tv, std::ptr::null_mut()) };
        if rc < 0 {
            return errno_ret(get_errno());
        }
        if tp != 0 {
            // struct timeval do Darwin arm64: i64 tv_sec; i32 tv_usec; padding.
            let mut buf = [0u8; 16];
            buf[0..8].copy_from_slice(&(tv.tv_sec as i64).to_le_bytes());
            buf[8..12].copy_from_slice(&(tv.tv_usec as u32).to_le_bytes());
            if mem.write(tp, &buf).is_err() {
                return errno_ret(libc::EFAULT);
            }
        }
        if tzp != 0 {
            // struct timezone { int tz_minuteswest; int tz_dsttime; }
            let tz = [0i32, 0];
            let bytes: Vec<u8> = tz.iter().flat_map(|v| v.to_le_bytes()).collect();
            if mem.write(tzp, &bytes).is_err() {
                return errno_ret(libc::EFAULT);
            }
        }
        if mach_abs != 0 {
            // Mach absolute time (timebase) não é implementado; escreve 0 em
            // vez de expor lixo. A libc normalmente passa NULL neste argumento.
            let zero = [0u8; 8];
            if mem.write(mach_abs, &zero).is_err() {
                return errno_ret(libc::EFAULT);
            }
        }
        0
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
        // O guest arredonda o comprimento para a página de 16KB (Darwin arm64).
        let len = match round_guest_page(len) {
            Ok(v) => v,
            Err(e) => return e,
        };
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
        if offset < 0 || (offset as u64) % GUEST_PAGE_SIZE != 0 {
            // Darwin exige offset múltiplo da página no mmap de arquivo.
            return errno_ret(libc::EINVAL);
        }
        match mem.map_file(addr, len, prot, host_fd, offset, fixed) {
            Ok(base) => base,
            Err(e) => errno_ret(e.errno()),
        }
    }

    /// madvise: o runtime não aplica políticas de reclaim; valida o range e
    /// retorna 0. MADV_DONTNEED etc. ficam para uma futura versão.
    fn sys_madvise(&self, mem: &GuestMemory, addr: u64, len: u64) -> u64 {
        let len = match round_guest_page(len) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if len == 0 {
            return errno_ret(libc::EINVAL);
        }
        if !mem.is_range_mapped(addr, len) {
            return errno_ret(libc::ENOMEM);
        }
        0
    }

    /// msync: mapeamentos privados/anônimos não têm cache de arquivo para
    /// flush; retorna 0 se o range (arredondado à página do guest) está mapeado.
    fn sys_msync(&self, mem: &GuestMemory, addr: u64, len: u64) -> u64 {
        let len = match round_guest_page(len) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if len == 0 {
            return errno_ret(libc::EINVAL);
        }
        if !mem.is_range_mapped(addr, len) {
            return errno_ret(libc::ENOMEM);
        }
        0
    }

    /// mincore: preenche o vec do guest com 1 por página de 16KB mapeada.
    fn sys_mincore(&self, mem: &GuestMemory, addr: u64, len: u64, vec_addr: u64) -> u64 {
        let len = match round_guest_page(len) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if len == 0 {
            return errno_ret(libc::EINVAL);
        }
        if !mem.is_range_mapped(addr, len) {
            return errno_ret(libc::ENOMEM);
        }
        let pages = (len / GUEST_PAGE_SIZE) as usize;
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
        // Páginas de 16KB: 0x20000 = 2 páginas do guest.
        let region = bsd.syscall(
            &mem,
            SYS_MMAP,
            [0, 0x20000, u64::from(PROT_READ | PROT_WRITE), MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        assert!(region >= BASE);
        let vec_addr = bsd.syscall(
            &mem,
            SYS_MMAP,
            [0, 0x10000, u64::from(PROT_READ | PROT_WRITE), MAP_ANON | MAP_PRIVATE, u64::MAX, 0],
        );
        assert!(vec_addr >= BASE);
        assert_eq!(
            bsd.syscall(&mem, SYS_MINCORE, [region, 0x20000, vec_addr, 0, 0, 0]),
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
        assert_eq!(SYS_UNLINK, 10);
        assert_eq!(SYS_GETUID, 24);
        assert_eq!(SYS_GETEUID, 25);
        assert_eq!(SYS_ACCESS, 33);
        assert_eq!(SYS_GETPPID, 39);
        assert_eq!(SYS_DUP, 41);
        assert_eq!(SYS_PIPE, 42);
        assert_eq!(SYS_GETGID, 47);
        assert_eq!(SYS_GETEGID, 43);
        assert_eq!(SYS_SYMLINK, 57);
        assert_eq!(SYS_READLINK, 58);
        assert_eq!(SYS_DUP2, 90);
        assert_eq!(SYS_GETTIMEOFDAY, 116);
        assert_eq!(SYS_MKDIR, 136);
        assert_eq!(GUEST_PAGE_SIZE, 16 * 1024);
    }

    use std::sync::atomic::{AtomicU32, Ordering};

static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

fn unique_tag() -> u32 {
    TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
}

struct Cleanup(Vec<std::path::PathBuf>);

impl Drop for Cleanup {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
        for p in &self.0 {
            let _ = std::fs::remove_dir(p);
        }
    }
}

fn put_str(mem: &GuestMemory, base: u64, off: u64, s: &str) -> u64 {
    let mut bytes = s.as_bytes().to_vec();
    bytes.push(0);
    let addr = base + off;
    mem.write(addr, &bytes).unwrap();
    addr
}

fn get_i32(mem: &GuestMemory, addr: u64) -> i32 {
    let mut b = [0u8; 4];
    mem.read(addr, &mut b).unwrap();
    i32::from_le_bytes(b)
}

#[test]
fn test_identity_syscalls() {
    let _lock = crate::memory::guest::memory_test_lock();
    let mem = create_default_guest_memory();
    let bsd = Bsd::new();
    assert_eq!(bsd.syscall(&mem, SYS_GETUID, [0; 6]), (unsafe { libc::getuid() }) as u64);
    assert_eq!(bsd.syscall(&mem, SYS_GETEUID, [0; 6]), (unsafe { libc::geteuid() }) as u64);
    assert_eq!(bsd.syscall(&mem, SYS_GETGID, [0; 6]), (unsafe { libc::getgid() }) as u64);
    assert_eq!(bsd.syscall(&mem, SYS_GETEGID, [0; 6]), (unsafe { libc::getegid() }) as u64);
    assert_eq!(bsd.syscall(&mem, SYS_GETPPID, [0; 6]), 1);
}

#[test]
fn test_access_symlink_readlink_unlink_mkdir() {
    let _lock = crate::memory::guest::memory_test_lock();
    let mem = create_default_guest_memory();
    let bsd = Bsd::new();
    let base = mem.map_anon(0x10000, PROT_READ | PROT_WRITE, 0).unwrap();
    let mut cleanup = Cleanup(vec![]);

    let dir = std::env::temp_dir().join(format!("zold_bsd_dir_{}_{}", std::process::id(), unique_tag()));
    let file = dir.join("file.txt");
    let link = dir.join("link");
    let target = dir.join("target.txt");
    cleanup.0.extend([dir.clone(), file.clone(), link.clone(), target.clone()]);

    let dir_s = put_str(&mem, base, 0x000, dir.to_str().unwrap());
    let file_s = put_str(&mem, base, 0x100, file.to_str().unwrap());
    let link_s = put_str(&mem, base, 0x200, link.to_str().unwrap());
    let target_s = put_str(&mem, base, 0x300, target.to_str().unwrap());
    let buf_addr = base + 0x800;

    // mkdir(dir) via guest
    assert_eq!(
        bsd.syscall(&mem, SYS_MKDIR, [dir_s, 0o755, 0, 0, 0, 0]),
        0
    );
    std::fs::write(&file, b"hello").unwrap();

    // access F_OK / R_OK
    assert_eq!(bsd.syscall(&mem, SYS_ACCESS, [file_s, 0, 0, 0, 0, 0]), 0); // F_OK
    assert_eq!(bsd.syscall(&mem, SYS_ACCESS, [file_s, 4, 0, 0, 0, 0]), 0); // R_OK

    // symlink(target, link) e readlink
    assert_eq!(
        bsd.syscall(&mem, SYS_SYMLINK, [target_s, link_s, 0, 0, 0, 0]),
        0
    );
    let n = bsd.syscall(&mem, SYS_READLINK, [link_s, buf_addr, 256, 0, 0, 0]);
    assert_eq!(n, target.to_string_lossy().len() as u64);
    let mut got = vec![0u8; n as usize];
    mem.read(buf_addr, &mut got).unwrap();
    assert_eq!(got, target.to_string_lossy().as_bytes());

    // unlink(file) e access -> ENOENT
    assert_eq!(
        bsd.syscall(&mem, SYS_UNLINK, [file_s, 0, 0, 0, 0, 0]),
        0
    );
    assert_eq!(
        bsd.syscall(&mem, SYS_ACCESS, [file_s, 0, 0, 0, 0, 0]),
        (-(libc::ENOENT as i64)) as u64
    );
}

#[test]
fn test_pipe_dup_dup2_fcntl() {
    let _lock = crate::memory::guest::memory_test_lock();
    let mem = create_default_guest_memory();
    let bsd = Bsd::new();
    let base = mem.map_anon(0x10000, PROT_READ | PROT_WRITE, 0).unwrap();
    let pipe_addr = base + 0x100;
    let buf = base + 0x800;
    let msg_hi = base + 0x900;
    let msg_dup = base + 0x920;
    let msg_dup2 = base + 0x940;
    let msg_fcntl = base + 0x960;
    mem.write(msg_hi, b"hi").unwrap();
    mem.write(msg_dup, b"dup").unwrap();
    mem.write(msg_dup2, b"dup2").unwrap();
    mem.write(msg_fcntl, b"fcntl").unwrap();

    assert_eq!(bsd.syscall(&mem, SYS_PIPE, [pipe_addr, 0, 0, 0, 0, 0]), 0);
    let r_i = get_i32(&mem, pipe_addr);
    let w_i = get_i32(&mem, pipe_addr + 4);
    let (r, w) = (r_i as u64, w_i as u64);
    assert!(r_i >= 3 && w_i >= 3);

    // write/read no pipe
    assert_eq!(bsd.syscall(&mem, SYS_WRITE, [w, msg_hi, 2, 0, 0, 0]), 2);
    let mut out = [0u8; 2];
    assert_eq!(bsd.syscall(&mem, SYS_READ, [r, buf, 2, 0, 0, 0]), 2);
    mem.read(buf, &mut out).unwrap();
    assert_eq!(&out, b"hi");

    // dup(r): lê dados novos pela duplicata
    let r2 = bsd.syscall(&mem, SYS_DUP, [r, 0, 0, 0, 0, 0]);
    assert!(r2 >= 3 && r2 != r);
    assert_eq!(bsd.syscall(&mem, SYS_WRITE, [w, msg_dup, 3, 0, 0, 0]), 3);
    let mut out2 = [0u8; 3];
    assert_eq!(bsd.syscall(&mem, SYS_READ, [r2, buf, 3, 0, 0, 0]), 3);
    mem.read(buf, &mut out2).unwrap();
    assert_eq!(&out2, b"dup");

    // dup2(r, 20) com 20 inexistente: aloca e mapeia
    assert_eq!(bsd.syscall(&mem, SYS_DUP2, [r, 20, 0, 0, 0, 0]), 0);
    assert_eq!(bsd.syscall(&mem, SYS_WRITE, [w, msg_dup2, 4, 0, 0, 0]), 4);
    let mut out3 = [0u8; 4];
    assert_eq!(bsd.syscall(&mem, SYS_READ, [20, buf, 4, 0, 0, 0]), 4);
    mem.read(buf, &mut out3).unwrap();
    assert_eq!(&out3, b"dup2");

    // dup2(r, w2) com w2 existente (dup de w): substitui w2 por leitura de r
    let w2 = bsd.syscall(&mem, SYS_DUP, [w, 0, 0, 0, 0, 0]);
    assert_eq!(bsd.syscall(&mem, SYS_DUP2, [r, w2, 0, 0, 0, 0]), 0);
    assert_eq!(bsd.syscall(&mem, SYS_WRITE, [w, msg_dup2, 4, 0, 0, 0]), 4);
    let mut out4 = [0u8; 4];
    assert_eq!(bsd.syscall(&mem, SYS_READ, [w2, buf, 4, 0, 0, 0]), 4);
    mem.read(buf, &mut out4).unwrap();
    assert_eq!(&out4, b"dup2");

    // fcntl F_DUPFD (0) retorna fd do guest novo
    let dup_fd = bsd.syscall(&mem, SYS_FCNTL, [w, 0, 0, 0, 0, 0]);
    assert!(dup_fd >= 3);
    assert_eq!(bsd.syscall(&mem, SYS_WRITE, [dup_fd, msg_fcntl, 5, 0, 0, 0]), 5);
    let mut out5 = [0u8; 5];
    assert_eq!(bsd.syscall(&mem, SYS_READ, [r, buf, 5, 0, 0, 0]), 5);
    mem.read(buf, &mut out5).unwrap();
    assert_eq!(&out5, b"fcntl");

    // F_GETFD/F_SETFD/F_GETFD
    assert_eq!(bsd.syscall(&mem, SYS_FCNTL, [w, 1, 0, 0, 0, 0]), 0); // F_GETFD
    assert_eq!(bsd.syscall(&mem, SYS_FCNTL, [w, 2, 1, 0, 0, 0]), 0); // F_SETFD(FD_CLOEXEC)
    assert_eq!(bsd.syscall(&mem, SYS_FCNTL, [w, 1, 0, 0, 0, 0]), 1); // F_GETFD == FD_CLOEXEC

    // limpeza
    for fd in [r_i, w_i, r2 as i32, 20, w2 as i32, dup_fd as i32] {
        let _ = bsd.syscall(&mem, SYS_CLOSE, [fd as u64, 0, 0, 0, 0, 0]);
    }
}

#[test]
fn test_gettimeofday() {
    let _lock = crate::memory::guest::memory_test_lock();
    let mem = create_default_guest_memory();
    let bsd = Bsd::new();
    let base = mem.map_anon(0x10000, PROT_READ | PROT_WRITE, 0).unwrap();
    let tp = base + 0x100;
    let tzp = base + 0x200;
    let mach = base + 0x300;
    assert_eq!(bsd.syscall(&mem, SYS_GETTIMEOFDAY, [tp, tzp, mach, 0, 0, 0]), 0);

    let mut tv = [0u8; 16];
    mem.read(tp, &mut tv).unwrap();
    let sec = u64::from_le_bytes(tv[0..8].try_into().unwrap());
    let usec = u32::from_le_bytes(tv[8..12].try_into().unwrap());
    assert!(sec > 1_600_000_000, "sec={sec}");
    assert!(usec < 1_000_000, "usec={usec}");

    let mut tz = [0u8; 8];
    mem.read(tzp, &mut tz).unwrap();
    assert_eq!(&tz, &[0u8; 8]);

    let mut ma = [0u8; 8];
    mem.read(mach, &mut ma).unwrap();
    assert_eq!(&ma, &[0u8; 8]); // mach_absolute_time não emulado: 0
}

#[test]
fn test_ioctl_tiocgwinsz_on_pipe_returns_enotty() {
    let _lock = crate::memory::guest::memory_test_lock();
    let mem = create_default_guest_memory();
    let bsd = Bsd::new();
    let base = mem.map_anon(0x10000, PROT_READ | PROT_WRITE, 0).unwrap();
    let pipe_addr = base + 0x100;
    let ws_addr = base + 0x800;
    assert_eq!(bsd.syscall(&mem, SYS_PIPE, [pipe_addr, 0, 0, 0, 0, 0]), 0);
    let r = get_i32(&mem, pipe_addr);
    // TIOCGWINSZ no ABI Darwin = 0x40087468; em pipe, o host responde ENOTTY.
    let rc = bsd.syscall(&mem, SYS_IOCTL, [r as u64, 0x40087468, ws_addr, 0, 0, 0]);
    assert_eq!(rc, (-(libc::ENOTTY as i64)) as u64);
    assert_eq!(bsd.syscall(&mem, SYS_CLOSE, [r as u32 as u64, 0, 0, 0, 0, 0]), 0);
}

}

impl Default for Bsd {
    fn default() -> Self {
        Self::new()
    }
}

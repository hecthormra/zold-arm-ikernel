// SPDX-License-Identifier: GPL-3.0-or-later

//! Minimal shell (sh) para o guest iOS ARM64.
//! Usa syscalls via brk #0x80 (interceptado pelo ikernel).
//! 
//! Syscalls suportados (número em x8, args em x0-x5):
//! 1 = exit, 3 = read, 4 = write, 5 = open, 6 = close, 20 = getpid, 199 = lseek

#![no_std]
#![no_main]
#![feature(naked_functions)]
#![feature(asm_const)]
#![feature(asm_sym)]

use core::arch::asm;
use core::panic::PanicInfo;
use core::fmt::Write;

// Syscall numbers (BSD/macOS ARM64)
const SYS_EXIT: u64 = 1;
const SYS_READ: u64 = 3;
const SYS_WRITE: u64 = 4;
const SYS_OPEN: u64 = 5;
const SYS_CLOSE: u64 = 6;
const SYS_GETPID: u64 = 20;
const SYS_LSEEK: u64 = 199;

// File descriptors
const STDIN_FD: u64 = 0;
const STDOUT_FD: u64 = 1;
const STDERR_FD: u64 = 2;

// O_RDONLY, O_WRONLY, O_RDWR
const O_RDONLY: u64 = 0;
const O_WRONLY: u64 = 1;
const O_RDWR: u64 = 2;

// ============================================================
// Syscall wrappers via brk #0x80
// ============================================================

#[inline(always)]
fn syscall0(num: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "mov x8, {}",
            "brk #0x80",
            in(reg) num,
            lateout("x0") ret,
            options(nostack)
        );
    }
    ret
}

#[inline(always)]
fn syscall1(num: u64, arg0: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "mov x8, {}",
            "mov x0, {}",
            "brk #0x80",
            in(reg) num,
            in(reg) arg0,
            lateout("x0") ret,
            options(nostack)
        );
    }
    ret
}

#[inline(always)]
fn syscall2(num: u64, arg0: u64, arg1: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "mov x8, {}",
            "mov x0, {}",
            "mov x1, {}",
            "brk #0x80",
            in(reg) num,
            in(reg) arg0,
            in(reg) arg1,
            lateout("x0") ret,
            options(nostack)
        );
    }
    ret
}

#[inline(always)]
fn syscall3(num: u64, arg0: u64, arg1: u64, arg2: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "mov x8, {}",
            "mov x0, {}",
            "mov x1, {}",
            "mov x2, {}",
            "brk #0x80",
            in(reg) num,
            in(reg) arg0,
            in(reg) arg1,
            in(reg) arg2,
            lateout("x0") ret,
            options(nostack)
        );
    }
    ret
}

// ============================================================
// BSD syscall wrappers
// ============================================================

fn exit(code: i32) -> ! {
    syscall1(SYS_EXIT, code as u64);
    loop {}
}

fn write(fd: u64, buf: &[u8]) -> isize {
    syscall3(SYS_WRITE, fd, buf.as_ptr() as u64, buf.len() as u64) as isize
}

fn read(fd: u64, buf: &mut [u8]) -> isize {
    syscall3(SYS_READ, fd, buf.as_ptr() as u64, buf.len() as u64) as isize
}

fn open(path: &str, flags: u64, mode: u64) -> isize {
    // Nota: path precisa ser ponteiro para string C
    // Para simplicidade, usamos path como ponteiro direto (string null-terminated)
    syscall3(SYS_OPEN, path.as_ptr() as u64, flags, mode) as isize
}

fn close(fd: u64) -> isize {
    syscall1(SYS_CLOSE, fd) as isize
}

fn getpid() -> u64 {
    syscall0(SYS_GETPID)
}

fn lseek(fd: u64, offset: i64, whence: u64) -> isize {
    syscall3(SYS_LSEEK, fd, offset as u64, whence) as isize
}

// ============================================================
// String utilities
// ============================================================

fn strlen(s: &str) -> usize {
    s.len()
}

fn strcmp(a: &str, b: &str) -> bool {
    a == b
}

// ============================================================
// Shell implementation
// ============================================================

const PROMPT: &str = "zold-sh$ ";
const MAX_INPUT: usize = 256;

struct Shell {
    input_buf: [u8; MAX_INPUT],
    cwd: [u8; 256],
}

impl Shell {
    fn new() -> Self {
        let mut cwd = [0u8; 256];
        cwd[0] = b'/';
        Self {
            input_buf: [0u8; MAX_INPUT],
            cwd,
        }
    }

    fn print(&self, s: &str) {
        write(STDOUT_FD, s.as_bytes());
    }

    fn println(&self, s: &str) {
        self.print(s);
        write(STDOUT_FD, b"\n");
    }

    fn print_prompt(&self) {
        // Mostrar cwd
        let cwd_str = core::str::from_utf8(&self.cwd).unwrap_or("/");
        let mut prompt = [0u8; 280];
        let cwd_bytes = cwd_str.as_bytes();
        let prompt_prefix = b"zold-sh:";
        let prompt_suffix = b"$ ";
        
        let mut i = 0;
        for &b in prompt_prefix { prompt[i] = b; i += 1; }
        for &b in cwd_bytes { prompt[i] = b; i += 1; }
        for &b in prompt_suffix { prompt[i] = b; i += 1; }
        
        write(STDOUT_FD, &prompt[..i]);
    }

    fn read_line(&mut self) -> Option<&str> {
        let mut len = 0;
        loop {
            let mut byte = [0u8; 1];
            let n = read(STDIN_FD, &mut byte);
            if n <= 0 {
                if len == 0 { return None; }
                break;
            }
            let c = byte[0];
            if c == b'\n' || c == b'\r' {
                break;
            }
            if c == 0x7f || c == b'\x08' { // backspace
                if len > 0 {
                    len -= 1;
                    write(STDOUT_FD, b"\x08 \x08"); // backspace visual
                }
            } else if len < MAX_INPUT - 1 {
                self.input_buf[len] = c;
                len += 1;
                write(STDOUT_FD, &[c]); // echo
            }
        }
        self.input_buf[len] = 0;
        write(STDOUT_FD, b"\n");
        core::str::from_utf8(&self.input_buf[..len]).ok()
    }

    fn parse_args(&self, line: &str) -> Option<(&str, &[&str])> {
        let mut parts = line.split_whitespace();
        let cmd = parts.next()?;
        let args: heapless::Vec<&str, 16> = parts.collect();
        Some((cmd, args.as_slice()))
    }

    fn execute(&mut self, cmd: &str, args: &[&str]) -> bool {
        match cmd {
            "exit" => {
                let code = args.get(0).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                exit(code);
            }
            "echo" => {
                let mut first = true;
                for arg in args {
                    if !first { write(STDOUT_FD, b" "); }
                    write(STDOUT_FD, arg.as_bytes());
                    first = false;
                }
                write(STDOUT_FD, b"\n");
            }
            "pwd" => {
                let cwd_str = core::str::from_utf8(&self.cwd).unwrap_or("/");
                self.println(cwd_str);
            }
            "help" => {
                self.println("Comandos disponiveis:");
                self.println("  exit [code]  - Sair do shell");
                self.println("  echo [args]  - Imprimir argumentos");
                self.println("  pwd          - Diretorio atual");
                self.println("  help         - Esta ajuda");
                self.println("  pid          - Mostrar PID");
            }
            "pid" => {
                let pid = getpid();
                let mut buf = [0u8; 32];
                let mut n = 0;
                let mut p = pid;
                if p == 0 { buf[n] = b'0'; n += 1; }
                let mut digits = [0u8; 20];
                let mut d = 0;
                while p > 0 {
                    digits[d] = b'0' + (p % 10) as u8;
                    p /= 10;
                    d += 1;
                }
                while d > 0 {
                    d -= 1;
                    buf[n] = digits[d];
                    n += 1;
                }
                buf[n] = b'\n';
                write(STDOUT_FD, &buf[..=n]);
            }
            "" => {} // linha vazia
            _ => {
                self.print("Comando nao encontrado: ");
                self.println(cmd);
            }
        }
        true
    }

    fn run(&mut self) {
        self.println("ZOLD ARM Shell - Digite 'help' para comandos");
        loop {
            self.print_prompt();
            if let Some(line) = self.read_line() {
                if let Some((cmd, args)) = self.parse_args(line) {
                    if !self.execute(cmd, args) {
                        break;
                    }
                }
            } else {
                break; // EOF
            }
        }
        self.println("Saindo...");
    }
}

// ============================================================
// Entry point
// ============================================================

#[no_mangle]
pub extern "C" fn _start() -> ! {
    let mut shell = Shell::new();
    shell.run();
    exit(0);
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    write(STDERR_FD, b"PANIC\n");
    exit(1);
}

// ============================================================
// Minimal heapless vec for args parsing
// ============================================================

mod heapless {
    pub struct Vec<T, const N: usize> {
        data: [Option<T>; N],
        len: usize,
    }

    impl<T: Copy, const N: usize> Vec<T, N> {
        pub const fn new() -> Self {
            Self {
                data: [None; N],
                len: 0,
            }
        }

        pub fn push(&mut self, value: T) -> Result<(), T> {
            if self.len < N {
                self.data[self.len] = Some(value);
                self.len += 1;
                Ok(())
            } else {
                Err(value)
            }
        }

        pub fn as_slice(&self) -> &[T] {
            // Safety: we only access up to len
            unsafe {
                core::slice::from_raw_parts(self.data.as_ptr() as *const T, self.len)
            }
        }
    }

    impl<T, const N: usize> core::iter::FromIterator<T> for Vec<T, N> {
        fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
            let mut vec = Self::new();
            for item in iter {
                let _ = vec.push(item);
            }
            vec
        }
    }
}
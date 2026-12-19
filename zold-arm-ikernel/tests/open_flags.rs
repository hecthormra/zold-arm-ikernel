// SPDX-License-Identifier: GPL-3.0-or-later
//
// Testes de traducao de flags de `open` (Darwin -> host) isolados em um binario
// de teste proprio: ficam em um processo separado dos testes de memoria do
// crate, que compartilham o mesmo espaco de enderecamento host (0x100000000+).
// Isso evita que testes paralelos no mesmo processo corrompam buffers do guest
// e percetem falhas intermitentes neste teste.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use zold_arm_ikernel::darwin::bsd::{Bsd, SYS_CLOSE, SYS_OPEN, SYS_WRITE};
use zold_arm_ikernel::memory::{create_default_guest_memory, GuestMemory, PROT_READ, PROT_WRITE};

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn unique_tag() -> u32 {
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

struct Cleanup(Vec<PathBuf>);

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

struct OpenFixture {
    mem: GuestMemory,
    bsd: Bsd,
    path: PathBuf,
    path_s: u64,
    data: u64,
    cleanup: Cleanup,
}

impl OpenFixture {
    fn new(tag: u32) -> Self {
        let mem = create_default_guest_memory();
        let bsd = Bsd::new();
        // Base alta e unica por fixture: dentro do range do guest, mas longe
        // do uso padrao (0x100000000) e da stack do runtime (0x1fff00000).
        let base = 0x1F8000000u64 + (tag as u64) * 0x10000;
        let base = mem
            .map_anon_fixed(base, 0x10000, PROT_READ | PROT_WRITE)
            .expect("mapear base do fixture");
        let dir = std::env::temp_dir().join(format!(
            "zold_open_dir_{}_{}_{}_{}",
            std::process::id(),
            tag,
            unique_tag(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("criar diretorio temporario");
        let path = dir.join("file.txt");
        let path_s = put_str(&mem, base, 0x100, path.to_str().unwrap());
        let data = base + 0x800;
        mem.write(data, b"ok").unwrap();
        let cleanup = Cleanup(vec![dir.clone(), path.clone()]);
        OpenFixture {
            mem,
            bsd,
            path,
            path_s,
            data,
            cleanup,
        }
    }

    fn open(&self, flags: i32, mode: u32) -> u64 {
        self.bsd
            .syscall(&self.mem, SYS_OPEN, [self.path_s, flags as u64, mode as u64, 0, 0, 0])
    }

    fn write(&self, fd: u32, len: u32) -> u64 {
        self.bsd
            .syscall(&self.mem, SYS_WRITE, [fd as u64, self.data, len as u64, 0, 0, 0])
    }

    fn close(&self, fd: u32) -> u64 {
        self.bsd
            .syscall(&self.mem, SYS_CLOSE, [fd as u64, 0, 0, 0, 0, 0])
    }
}

#[test]
fn open_flags_darwin_translation() {
    // O_CREAT | O_WRONLY | O_TRUNC (Darwin: 0x200 | 1 | 0x400)
    let f = OpenFixture::new(1);
    let fd = f.open(1 | 0x200 | 0x400, 0o644) as i32;
    assert!(fd >= 3, "open criacao falhou: {fd}");
    assert_eq!(f.write(fd as u32, 2), 2);
    assert_eq!(f.close(fd as u32), 0);
    assert_eq!(std::fs::read_to_string(&f.path).unwrap(), "ok");

    // O_WRONLY | O_TRUNC (sem O_CREAT) trunca
    let fd_trunc = f.open(1 | 0x400, 0o644) as i32;
    assert!(fd_trunc >= 3, "open trunc falhou: {fd_trunc}");
    assert_eq!(f.write(fd_trunc as u32, 2), 2);
    assert_eq!(f.close(fd_trunc as u32), 0);
    assert_eq!(std::fs::read_to_string(&f.path).unwrap(), "ok");

    // O_CREAT | O_EXCL | O_WRONLY sobre existente -> EEXIST
    let fd_excl = f.open(1 | 0x200 | 0x800, 0o644);
    assert_eq!(fd_excl, (-(libc::EEXIST as i64)) as u64, "O_EXCL deveria retornar EEXIST");
}
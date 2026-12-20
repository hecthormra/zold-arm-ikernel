// SPDX-License-Identifier: GPL-3.0-or-later

//! Gerenciamento de memória virtual do convidado (guest).
//!
//! O espaço do guest é 4 GB em ARM64, de 0x100000000 a 0x200000000.
//! As regiões são mapeadas com `mmap` real no processo hospedeiro: o guest
//! executa nativamente, então precisa de endereços reais. O mapeamento é
//! preguiçoso (lazy): a região de 4 GB não é reservada como RAM; páginas são
//! commitadas pelo kernel quando tocadas. `MAP_NORESERVE` é usado para
//! anônimos e `MAP_FIXED_NOREPLACE` evita sobrescrever mapeamentos do host.
//!
//! Suporta `mmap`/`munmap`/`mprotect`/`brk` com divisão e junção de regiões
//! (split/merge), proteções por região e validação de bounds. Endereços não
//! mapeados são detectados antes de acessar a memória, em vez de causar
//! SIGSEGV no processo hospedeiro.

use parking_lot::RwLock;

/// Página usada pelo guest (ARM64/Linux/Darwin: 4 KiB).
const PAGE_SIZE: u64 = 4096;

/// `MAP_FIXED_NOREPLACE` (Linux/Android >= 4.17). Não sobrescreve mapeamentos.
const MAP_FIXED_NOREPLACE: i32 = 0x100_000;

/// Erros de gerenciamento de memória do guest.
#[derive(Debug, thiserror::Error)]
pub enum GuestMemError {
    #[error("Endereço não mapeado: {0:#x}")]
    Unmapped(u64),
    #[error("Violação de proteção: {0:#x}")]
    Protection(u64),
    #[error("Endereço inválido: {0:#x}")]
    InvalidAddr(u64),
    #[error("Sem memória: {0}")]
    OOM(String),
    #[error("Erro mmap/mprotect/munmap: {0}")]
    Mmap(String),
    #[error("Erro de sistema: {0}")]
    Errno(i32),
}

impl GuestMemError {
    /// Converte o erro para o errno correspondente (convencionado para syscalls).
    pub fn errno(&self) -> i32 {
        match self {
            GuestMemError::Errno(code) => *code,
            GuestMemError::Unmapped(_) | GuestMemError::Protection(_) => libc::EFAULT,
            GuestMemError::InvalidAddr(_) => libc::EINVAL,
            GuestMemError::OOM(_) | GuestMemError::Mmap(_) => libc::ENOMEM,
        }
    }
}

/// Região de memória mapeada no espaço do guest (mmap real do processo).
#[derive(Debug)]
struct MappedRegion {
    base: u64,
    size: u64,
    prot: u32, // PROT_READ | PROT_WRITE | PROT_EXEC
    data: *mut u8,
}

// O acesso é serializado pelo RwLock de GuestMemory e os ponteiros nunca
// mudam de endereço; o Send/Sync explícito evita que o Arc seja barrado.
unsafe impl Send for MappedRegion {}
unsafe impl Sync for MappedRegion {}

// Sem impl Drop: a propriedade das páginas hospedeiras é do GuestMemory,
// que desmapeia tudo no Drop. remove_range_locked desmapeia explicitamente
// apenas o trecho removido, para que as partes mantidas não sejam inválidas.

/// Estado do brk (extensão do runtime; XNU moderno não expõe brk).
#[derive(Debug, Clone, Copy)]
struct BrkState {
    current: u64,
    minimum: u64,
    initialized: bool,
}

impl Default for BrkState {
    fn default() -> Self {
        Self {
            current: 0,
            minimum: 0,
            initialized: false,
        }
    }
}

/// Gerenciador de memória virtual do guest.
pub struct GuestMemory {
    regions: RwLock<Vec<MappedRegion>>,
    /// Base do espaço de endereçamento do guest (ex: 0x100000000).
    base_addr: u64,
    /// Tamanho total do espaço (ex: 4GB).
    size: u64,
    brk: RwLock<BrkState>,
}

impl Drop for GuestMemory {
    fn drop(&mut self) {
        let mut regions = self.regions.write();
        for r in regions.iter() {
            if !r.data.is_null() {
                unsafe {
                    libc::munmap(r.data as *mut libc::c_void, r.size as usize);
                }
            }
        }
        regions.clear();
    }
}

impl GuestMemory {
    /// Cria um novo espaço de memória do guest.
    ///
    /// Não reserva RAM: apenas define o range lógico. As regiões são
    /// mapeadas sob demanda com `mmap` (páginas reais só ao tocar).
    pub fn new(base_addr: u64, size: u64) -> Self {
        Self {
            regions: RwLock::new(Vec::new()),
            base_addr,
            size,
            brk: RwLock::new(BrkState::default()),
        }
    }

    fn in_range(&self, addr: u64, size: u64) -> bool {
        let Some(end) = addr.checked_add(size) else {
            return false;
        };
        let Some(max_end) = self.base_addr.checked_add(self.size) else {
            return false;
        };
        addr >= self.base_addr && end <= max_end
    }

    /// Mapeia uma região fixa (semântica MAP_FIXED), substituindo sobreposições
    /// já conhecidas pelo gerenciador. Usado pelo loader e por mmap MAP_FIXED.
    pub fn map(&self, addr: u64, size: u64, prot: u32) -> Result<(), GuestMemError> {
        if size == 0 {
            return Err(GuestMemError::InvalidAddr(addr));
        }
        let prot = validate_prot(prot)?;
        let addr = align_down(addr);
        let size = match align_up_checked(size) {
            Some(v) => v,
            None => return Err(GuestMemError::InvalidAddr(addr)),
        };
        if !self.in_range(addr, size) {
            return Err(GuestMemError::InvalidAddr(addr));
        }

        let mut regions = self.regions.write();
        remove_range_locked(&mut regions, addr, size);

        let mut ptr = map_anonymous(addr, size, prot, MAP_FIXED_NOREPLACE);
        if ptr == libc::MAP_FAILED {
            let err = last_errno();
            if err == libc::EINVAL {
                // Kernel do host sem suporte a MAP_FIXED_NOREPLACE (introduzido
                // no Linux 4.17). Como fallback de protótipo para o range
                // reservado ao guest, tenta MAP_FIXED. Pode sobrescrever um
                // mapeamento existente; aceitável apenas dentro do range do
                // guest (0x100000000..0x200000000) que é reservado ao runtime.
                ptr = map_anonymous(addr, size, prot, libc::MAP_FIXED);
                if ptr != libc::MAP_FAILED {
                    regions.push(MappedRegion {
                        base: addr,
                        size,
                        prot,
                        data: ptr as *mut u8,
                    });
                    regions.sort_by_key(|r| r.base);
                    return Ok(());
                }
                let err2 = last_errno();
                return Err(GuestMemError::Mmap(format!(
                    "mmap FIXED_NOREPLACE(addr={addr:#x}) errno={err}; fallback FIXED errno={err2}"
                )));
            }
            // Se sobrou um mapeamento do host fora da nossa tabela, NOREPLACE
            // falha com EEXIST: não sobrescrevemos nada.
            return Err(GuestMemError::Mmap(format!(
                "mmap FIXED_NOREPLACE(addr={addr:#x}) errno={err}"
            )));
        }

        regions.push(MappedRegion {
            base: addr,
            size,
            prot,
            data: ptr as *mut u8,
        });
        regions.sort_by_key(|r| r.base);
        Ok(())
    }

    /// Aloca uma região anônima sem MAP_FIXED, usando o endereço `hint` como
    /// dica (se estiver livre) ou procurando um gap dentro dos 4 GB.
    /// Retorna o endereço base escolhido.
    pub fn map_anon(&self, len: u64, prot: u32, hint: u64) -> Result<u64, GuestMemError> {
        if len == 0 {
            return Err(GuestMemError::InvalidAddr(0));
        }
        let prot = validate_prot(prot)?;
        let size = match align_up_checked(len) {
            Some(v) => v,
            None => return Err(GuestMemError::InvalidAddr(0)),
        };
        let max_end = match self.base_addr.checked_add(self.size) {
            Some(v) => v,
            None => return Err(GuestMemError::InvalidAddr(hint)),
        };
        if size > self.size {
            return Err(GuestMemError::OOM("memória maior que o espaço do guest".into()));
        }
        // Se a dica não cabe no espaço do guest, falha em vez de ignorar a dica.
        let hint_aligned = align_down(hint);
        if hint != 0 && hint_aligned.checked_add(size).map_or(true, |e| e > max_end) {
            return Err(GuestMemError::InvalidAddr(hint));
        }

        let mut regions = self.regions.write();
        let mut candidate = match find_free_locked(&regions, self.base_addr, self.size, size, hint) {
            Some(a) => a,
            None => return Err(GuestMemError::OOM("sem gap no espaço do guest".into())),
        };

        // Se houver um mapeamento do host não rastreado no gap, NOREPLACE falha
        // com EEXIST; avançamos e tentamos de novo (limitado).
        for _ in 0..4096 {
            let ptr = map_anonymous(candidate, size, prot, MAP_FIXED_NOREPLACE);
            if ptr != libc::MAP_FAILED {
                regions.push(MappedRegion {
                    base: candidate,
                    size,
                    prot,
                    data: ptr as *mut u8,
                });
                regions.sort_by_key(|r| r.base);
                return Ok(candidate);
            }
            let err = last_errno();
            if err != libc::EEXIST {
                return Err(GuestMemError::Errno(err));
            }
            candidate = align_up(candidate + PAGE_SIZE);
            if candidate > max_end - size {
                return Err(GuestMemError::OOM("sem gap disponível (host)".into()));
            }
        }
        Err(GuestMemError::OOM("falha ao alocar memória do guest".into()))
    }

    /// Mapeia anônimo em endereço fixo (MAP_FIXED), substituindo sobreposições
    /// conhecidas. Retorna o endereço base.
    pub fn map_anon_fixed(&self, addr: u64, len: u64, prot: u32) -> Result<u64, GuestMemError> {
        if len == 0 {
            return Err(GuestMemError::InvalidAddr(0));
        }
        let prot = validate_prot(prot)?;
        let addr = align_down(addr);
        let size = match align_up_checked(len) {
            Some(v) => v,
            None => return Err(GuestMemError::InvalidAddr(addr)),
        };
        if !self.in_range(addr, size) {
            return Err(GuestMemError::InvalidAddr(addr));
        }
        let mut regions = self.regions.write();
        remove_range_locked(&mut regions, addr, size);
        let ptr = map_anonymous(addr, size, prot, MAP_FIXED_NOREPLACE);
        if ptr == libc::MAP_FAILED {
            let err = last_errno();
            return Err(GuestMemError::Errno(if err == libc::EEXIST {
                libc::ENOMEM
            } else {
                err
            }));
        }
        regions.push(MappedRegion {
            base: addr,
            size,
            prot,
            data: ptr as *mut u8,
        });
        regions.sort_by_key(|r| r.base);
        Ok(addr)
    }

    /// Mapeia arquivo (MAP_PRIVATE por padrão) a partir de um fd hospedeiro.
    /// `fixed` indica MAP_FIXED do guest. O offset deve ser múltiplo de página.
    pub fn map_file(
        &self,
        hint: u64,
        len: u64,
        prot: u32,
        host_fd: i32,
        offset: i64,
        fixed: bool,
    ) -> Result<u64, GuestMemError> {
        if len == 0 {
            return Err(GuestMemError::InvalidAddr(0));
        }
        let prot = validate_prot(prot)?;
        if offset < 0 || (offset as u64) % PAGE_SIZE != 0 {
            return Err(GuestMemError::Errno(libc::EINVAL));
        }
        let size = match align_up_checked(len) {
            Some(v) => v,
            None => return Err(GuestMemError::InvalidAddr(0)),
        };
        if size > self.size {
            return Err(GuestMemError::OOM("memória maior que o espaço do guest".into()));
        }

        let mut regions = self.regions.write();
        let candidate = if fixed {
            let addr = align_down(hint);
            if !self.in_range(addr, size) {
                return Err(GuestMemError::InvalidAddr(addr));
            }
            remove_range_locked(&mut regions, addr, size);
            addr
        } else {
            match find_free_locked(&regions, self.base_addr, self.size, size, hint) {
                Some(a) => a,
                None => return Err(GuestMemError::OOM("sem gap no espaço do guest".into())),
            }
        };

        let flags = libc::MAP_PRIVATE | MAP_FIXED_NOREPLACE;
        let ptr = unsafe {
            libc::mmap(
                candidate as *mut libc::c_void,
                size as usize,
                host_prot(prot),
                flags,
                host_fd,
                offset,
            )
        };
        if ptr == libc::MAP_FAILED {
            let err = last_errno();
            return Err(GuestMemError::Errno(if err == libc::EEXIST { libc::ENOMEM } else { err }));
        }

        regions.push(MappedRegion {
            base: candidate,
            size,
            prot,
            data: ptr as *mut u8,
        });
        regions.sort_by_key(|r| r.base);
        Ok(candidate)
    }

    /// Desmapeia todas as páginas que intersectam [addr, addr+size), dividindo
    /// regiões existentes. Retorna Ok mesmo se parte do range não estiver
    /// mapeado (comportamento POSIX de munmap).
    pub fn unmap(&self, addr: u64, size: u64) -> Result<(), GuestMemError> {
        if size == 0 {
            return Err(GuestMemError::InvalidAddr(0));
        }
        let addr = align_down(addr);
        let size = match align_up_checked(size) {
            Some(v) => v,
            None => return Err(GuestMemError::InvalidAddr(addr)),
        };
        if !self.in_range(addr, size) {
            return Err(GuestMemError::InvalidAddr(addr));
        }
        let mut regions = self.regions.write();
        remove_range_locked(&mut regions, addr, size);
        Ok(())
    }

    /// Altera proteção de um range inteiramente mapeado, dividindo regiões
    /// nos limites. Retorna ENOMEM se algum page do range não estiver mapeado.
    pub fn protect(&self, addr: u64, size: u64, prot: u32) -> Result<(), GuestMemError> {
        if size == 0 {
            return Err(GuestMemError::InvalidAddr(0));
        }
        let prot = validate_prot(prot)?;
        let addr = align_down(addr);
        let size = match align_up_checked(size) {
            Some(v) => v,
            None => return Err(GuestMemError::InvalidAddr(addr)),
        };
        if !self.in_range(addr, size) {
            return Err(GuestMemError::InvalidAddr(addr));
        }
        let end = addr + size;

        let mut regions = self.regions.write();

        // Verifica cobertura antes de mexer em qualquer coisa.
        let mut cursor = addr;
        for r in regions.iter() {
            if r.base >= end {
                break;
            }
            if r.base > cursor {
                return Err(GuestMemError::Errno(libc::ENOMEM));
            }
            cursor = cursor.max(r.base + r.size);
            if cursor >= end {
                break;
            }
        }
        if cursor < end {
            return Err(GuestMemError::Errno(libc::ENOMEM));
        }

        let mut changed: Vec<(*mut u8, u64, u32)> = Vec::new();
        for r in regions.iter() {
            let r_end = r.base + r.size;
            if r_end <= addr || r.base >= end {
                continue;
            }
            let inter_base = r.base.max(addr);
            let inter_size = r_end.min(end) - inter_base;
            changed.push((
                r.data.wrapping_add((inter_base - r.base) as usize),
                inter_size,
                r.prot,
            ));
        }

        // Aplica o mprotect real com rollback em caso de falha.
        for (i, &(data, size, _)) in changed.iter().enumerate() {
            let rc = unsafe { libc::mprotect(data as *mut libc::c_void, size as usize, host_prot(prot)) };
            if rc != 0 {
                for &(data, size, old_prot) in changed[..i].iter().rev() {
                    unsafe {
                        libc::mprotect(data as *mut libc::c_void, size as usize, host_prot(old_prot));
                    }
                }
                return Err(GuestMemError::Errno(last_errno()));
            }
        }

        let mut new_regions: Vec<MappedRegion> = Vec::with_capacity(regions.len() * 2);
        for r in regions.drain(..) {
            let r_end = r.base + r.size;
            if r_end <= addr || r.base >= end {
                new_regions.push(r);
                continue;
            }
            if addr > r.base {
                new_regions.push(MappedRegion {
                    base: r.base,
                    size: addr - r.base,
                    prot: r.prot,
                    data: r.data,
                });
            }
            if end < r_end {
                new_regions.push(MappedRegion {
                    base: end,
                    size: r_end - end,
                    prot: r.prot,
                    data: r.data.wrapping_add((end - r.base) as usize),
                });
            }
            let inter_base = r.base.max(addr);
            let inter_size = r_end.min(end) - inter_base;
            new_regions.push(MappedRegion {
                base: inter_base,
                size: inter_size,
                prot,
                data: r.data.wrapping_add((inter_base - r.base) as usize),
            });
        }
        new_regions.sort_by_key(|r| r.base);
        *regions = new_regions;
        Ok(())
    }

    /// Lê dados da memória do guest, validando cada page contra proteções.
    pub fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), GuestMemError> {
        let regions = self.regions.read();
        let mut offset = 0usize;
        while offset < buf.len() {
            let gaddr = addr
                .checked_add(offset as u64)
                .ok_or(GuestMemError::InvalidAddr(addr))?;
            let r = regions
                .iter()
                .find(|r| gaddr >= r.base && gaddr < r.base + r.size)
                .ok_or(GuestMemError::Unmapped(gaddr))?;
            if r.prot & PROT_READ == 0 {
                return Err(GuestMemError::Protection(gaddr));
            }
            let avail = (r.base + r.size - gaddr) as usize;
            let to_copy = avail.min(buf.len() - offset);
            let src = unsafe { std::slice::from_raw_parts(r.data.add((gaddr - r.base) as usize), to_copy) };
            buf[offset..offset + to_copy].copy_from_slice(src);
            offset += to_copy;
        }
        Ok(())
    }

    /// Escreve dados na memória do guest, validando cada page contra proteções.
    pub fn write(&self, addr: u64, buf: &[u8]) -> Result<(), GuestMemError> {
        let regions = self.regions.write();
        let mut offset = 0usize;
        while offset < buf.len() {
            let gaddr = addr
                .checked_add(offset as u64)
                .ok_or(GuestMemError::InvalidAddr(addr))?;
            let r = regions
                .iter()
                .find(|r| gaddr >= r.base && gaddr < r.base + r.size)
                .ok_or(GuestMemError::Unmapped(gaddr))?;
            if r.prot & PROT_WRITE == 0 {
                return Err(GuestMemError::Protection(gaddr));
            }
            let avail = (r.base + r.size - gaddr) as usize;
            let to_copy = avail.min(buf.len() - offset);
            let dst = unsafe { std::slice::from_raw_parts_mut(r.data.add((gaddr - r.base) as usize), to_copy) };
            dst.copy_from_slice(&buf[offset..offset + to_copy]);
            offset += to_copy;
        }
        Ok(())
    }

    /// Lê um u64 da memória do guest (little-endian).
    pub fn read_u64(&self, addr: u64) -> Result<u64, GuestMemError> {
        let mut buf = [0u8; 8];
        self.read(addr, &mut buf)?;
        Ok(u64::from_le_bytes(buf))
    }

    /// Escreve um u64 na memória do guest (little-endian).
    pub fn write_u64(&self, addr: u64, val: u64) -> Result<(), GuestMemError> {
        self.write(addr, &val.to_le_bytes())
    }

    /// Lê um u32 da memória do guest (little-endian).
    pub fn read_u32(&self, addr: u64) -> Result<u32, GuestMemError> {
        let mut buf = [0u8; 4];
        self.read(addr, &mut buf)?;
        Ok(u32::from_le_bytes(buf))
    }

    /// Escreve um u32 na memória do guest (little-endian).
    pub fn write_u32(&self, addr: u64, val: u32) -> Result<(), GuestMemError> {
        self.write(addr, &val.to_le_bytes())
    }

    /// Lê um u8 da memória do guest.
    pub fn read_u8(&self, addr: u64) -> Result<u8, GuestMemError> {
        let mut buf = [0u8; 1];
        self.read(addr, &mut buf)?;
        Ok(buf[0])
    }

    /// Escreve um u8 na memória do guest.
    pub fn write_u8(&self, addr: u64, val: u8) -> Result<(), GuestMemError> {
        self.write(addr, &[val])
    }

    /// Encontra a região que contém o endereço.
    pub fn find_region(&self, addr: u64) -> Option<(u64, u64, u32)> {
        let regions = self.regions.read();
        for r in regions.iter() {
            if addr >= r.base && addr < r.base + r.size {
                return Some((r.base, r.size, r.prot));
            }
        }
        None
    }

    /// Retorna todas as regiões mapeadas com permissão de execução (PROT_EXEC).
    /// Útil para patchar instruções svc #0x80 -> brk #0x80.
    pub fn exec_regions(&self) -> Vec<(u64, u64)> {
        let regions = self.regions.read();
        regions
            .iter()
            .filter(|r| r.prot & PROT_EXEC != 0)
            .map(|r| (r.base, r.size))
            .collect()
    }

    /// Percorre todas as palavras de 32 bits das regiões executáveis e aplica `f`;
    /// quando `f` devolve `Some(nova)`, a palavra é substituída (patch de código).
    ///
    /// Regiões sem PROT_WRITE ganham escrita temporária no mprotect real (sem EXEC
    /// durante o patch, para respeitar W^X) e voltam à proteção original depois;
    /// o icache é invalidado nas regiões alteradas. Retorna quantas palavras mudaram.
    pub fn patch_exec_words<F: FnMut(u32) -> Option<u32>>(&self, mut f: F) -> Result<usize, GuestMemError> {
        let regions = self.regions.write();
        let mut count = 0usize;
        for r in regions.iter().filter(|r| r.prot & PROT_EXEC != 0) {
            let len = (r.size as usize) & !3;
            if len == 0 {
                continue;
            }
            let base = r.data as *mut libc::c_void;
            let need_rw = r.prot & PROT_WRITE == 0 || r.prot & PROT_EXEC != 0;
            if need_rw {
                let rc = unsafe { libc::mprotect(base, r.size as usize, libc::PROT_READ | libc::PROT_WRITE) };
                if rc != 0 {
                    return Err(GuestMemError::Errno(last_errno()));
                }
            }
            let words = unsafe { std::slice::from_raw_parts_mut(r.data as *mut u32, len / 4) };
            let mut changed = 0usize;
            for w in words.iter_mut() {
                if let Some(n) = f(*w) {
                    *w = n;
                    changed += 1;
                }
            }
            if need_rw {
                let rc = unsafe { libc::mprotect(base, r.size as usize, host_prot(r.prot)) };
                if rc != 0 {
                    return Err(GuestMemError::Errno(last_errno()));
                }
            }
            if changed > 0 {
                flush_icache(r.data, len);
            }
            count += changed;
        }
        Ok(count)
    }

    /// Retorna o maior endereço final mapeado (para inicializar o brk).
    pub fn highest_addr(&self) -> Option<u64> {
        self.regions.read().iter().map(|r| r.base + r.size).max()
    }

    /// True se [addr, addr+size) está totalmente coberto por regiões mapeadas.
    pub fn is_range_mapped(&self, addr: u64, size: u64) -> bool {
        if size == 0 {
            return true;
        }
        let addr = align_down(addr);
        let size = match align_up_checked(size) {
            Some(v) => v,
            None => return false,
        };
        let Some(end) = addr.checked_add(size) else {
            return false;
        };
        let regions = self.regions.read();
        let mut cursor = addr;
        for r in regions.iter() {
            if r.base >= end {
                break;
            }
            if r.base > cursor {
                return false;
            }
            cursor = cursor.max(r.base + r.size);
            if cursor >= end {
                return true;
            }
        }
        cursor >= end
    }

    /// Inicializa o brk em `addr` (alinhado a página). Deve ser chamado após
    /// carregar o binário, antes que o guest use brk.
    pub fn init_brk(&self, addr: u64) -> Result<(), GuestMemError> {
        let addr = align_up(addr);
        if !self.in_range(addr, 0) {
            return Err(GuestMemError::InvalidAddr(addr));
        }
        let mut brk = self.brk.write();
        brk.current = addr;
        brk.minimum = addr;
        brk.initialized = true;
        Ok(())
    }

    /// Implementação de brk (extensão; x86/arm Linux usam 214, XNU não).
    /// Retorna o break atual (ou o novo, alinhado) ou erro.
    pub fn sys_brk(&self, new: u64) -> Result<u64, GuestMemError> {
        let (current, minimum, initialized) = {
            let brk = self.brk.read();
            (brk.current, brk.minimum, brk.initialized)
        };
        if !initialized {
            return Err(GuestMemError::Errno(libc::ENOSYS));
        }
        if new == 0 {
            return Ok(current);
        }
        if new < minimum {
            return Err(GuestMemError::Errno(libc::EINVAL));
        }
        if new == current {
            return Ok(current);
        }
        if new > current {
            let end = match align_up_checked(new) {
                Some(v) => v,
                None => return Err(GuestMemError::Errno(libc::EINVAL)),
            };
            let max_end = match self.base_addr.checked_add(self.size) {
                Some(v) => v,
                None => return Err(GuestMemError::Errno(libc::ENOMEM)),
            };
            if end > max_end {
                return Err(GuestMemError::Errno(libc::ENOMEM));
            }
            self.map_anon(end - current, PROT_READ | PROT_WRITE, current)?;
            let mut brk = self.brk.write();
            brk.current = end;
            Ok(end)
        } else {
            let start = align_down(new);
            if start > minimum {
                let size = current - start;
                if size > 0 {
                    self.unmap(start, size)?;
                }
            }
            let mut brk = self.brk.write();
            brk.current = start;
            Ok(start)
        }
    }
}

fn validate_prot(prot: u32) -> Result<u32, GuestMemError> {
    if prot & !(PROT_READ | PROT_WRITE | PROT_EXEC) != 0 {
        return Err(GuestMemError::Errno(libc::EINVAL));
    }
    Ok(prot)
}

/// Invalida o cache de instruções após alterar código (necessário em AArch64 real).
#[cfg(target_arch = "aarch64")]
fn flush_icache(ptr: *mut u8, len: usize) {
    let start = ptr as usize & !63;
    let end = ptr as usize + len;
    unsafe {
        let mut a = start;
        while a < end {
            core::arch::asm!("dc cvau, {0}", in(reg) a, options(nostack));
            a += 64;
        }
        core::arch::asm!("dsb ish", options(nostack));
        let mut a = start;
        while a < end {
            core::arch::asm!("ic ivau, {0}", in(reg) a, options(nostack));
            a += 64;
        }
        core::arch::asm!("dsb ish", "isb", options(nostack));
    }
}

#[cfg(not(target_arch = "aarch64"))]
fn flush_icache(_ptr: *mut u8, _len: usize) {}

fn host_prot(prot: u32) -> i32 {
    let mut p = 0;
    if prot & PROT_READ != 0 {
        p |= libc::PROT_READ;
    }
    if prot & PROT_WRITE != 0 {
        p |= libc::PROT_WRITE;
    }
    if prot & PROT_EXEC != 0 {
        p |= libc::PROT_EXEC;
    }
    p
}

fn align_down(x: u64) -> u64 {
    x & !(PAGE_SIZE - 1)
}

fn align_up(x: u64) -> u64 {
    (x + PAGE_SIZE - 1) & !(PAGE_SIZE - 1)
}

fn align_up_checked(x: u64) -> Option<u64> {
    x.checked_add(PAGE_SIZE - 1).map(|v| v & !(PAGE_SIZE - 1))
}

fn last_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::ENOMEM)
}

fn map_anonymous(addr: u64, size: u64, prot: u32, flags_extra: i32) -> *mut libc::c_void {
    unsafe {
        libc::mmap(
            addr as *mut libc::c_void,
            size as usize,
            host_prot(prot),
            libc::MAP_ANONYMOUS | libc::MAP_PRIVATE | libc::MAP_NORESERVE | flags_extra,
            -1,
            0,
        )
    }
}

/// Remove [addr, addr+size) do vetor de regiões, dividindo as que cruzam a
/// fronteira. O trecho removido é dropado (o Drop chama munmap). Chamador deve
/// manter o write lock.
fn remove_range_locked(regions: &mut Vec<MappedRegion>, addr: u64, size: u64) {
    let Some(end) = addr.checked_add(size) else {
        return;
    };
    let mut kept = Vec::with_capacity(regions.len() + 2);
    for r in regions.drain(..) {
        let r_end = r.base + r.size;
        if end <= r.base || addr >= r_end {
            kept.push(r);
            continue;
        }
        if addr > r.base {
            kept.push(MappedRegion {
                base: r.base,
                size: addr - r.base,
                prot: r.prot,
                data: r.data,
            });
        }
        if end < r_end {
            kept.push(MappedRegion {
                base: end,
                size: r_end - end,
                prot: r.prot,
                data: r.data.wrapping_add((end - r.base) as usize),
            });
        }
        // Trecho removido (interseção): desmapeia no host. As partes mantidas
        // acima continuam válidas porque não desmapeamos a região inteira.
        let rem_base = r.base.max(addr);
        let rem_end = r_end.min(end);
        if rem_end > rem_base {
            unsafe {
                libc::munmap(
                    r.data.wrapping_add((rem_base - r.base) as usize) as *mut libc::c_void,
                    (rem_end - rem_base) as usize,
                );
            }
        }
    }
    *regions = kept;
}

/// Encontra um gap alinhado para `len` dentro do espaço do guest.
/// `hint != 0` é usado como dica (alinhada para baixo); senão, começa em base.
fn find_free_locked(
    regions: &[MappedRegion],
    base: u64,
    size: u64,
    len: u64,
    hint: u64,
) -> Option<u64> {
    let max_end = base.checked_add(size)?;
    let mut candidate = if hint != 0 { align_down(hint) } else { base };
    if candidate < base {
        candidate = base;
    }
    loop {
        let end = candidate.checked_add(len)?;
        if end > max_end {
            return None;
        }
        let idx = regions.partition_point(|r| r.base + r.size <= candidate);
        match regions.get(idx) {
            Some(r) if r.base < end => {
                candidate = align_up(r.base + r.size);
            }
            _ => return Some(candidate),
        }
    }
}

/// Constantes de proteção (compatíveis com POSIX mmap e Darwin arm64).
pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;
pub const PROT_EXEC: u32 = 4;
pub const PROT_NONE: u32 = 0;

/// Helper para criar GuestMemory com layout típico iOS (4GB a partir de 0x100000000).
pub fn create_default_guest_memory() -> GuestMemory {
    // iOS usa 0x100000000 (4GB) como base do espaço de usuário em ARM64.
    // O range é lógico; não reservamos 4GB de RAM.
    GuestMemory::new(0x100000000, 0x100000000)
}

/// GuestMemory maior (8GB) para bundles com o dyld_shared_cache completo.
/// O cache de iOS 16 tem imagens até ~0x217304000; o stack fica em 0x2f0000000.
pub fn create_bundle_guest_memory() -> GuestMemory {
    GuestMemory::new(0x100000000, 0x200000000)
}

#[cfg(test)]
pub(crate) fn memory_test_lock() -> std::sync::MutexGuard<'static, ()> {
    // Testes de memória usam o mesmo range host 0x100000000; serializam para
    // não colidir (o guest é um espaço de endereçamento por processo).
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x100000000;

    fn mem() -> (std::sync::MutexGuard<'static, ()>, GuestMemory) {
        let _lock = memory_test_lock();
        (_lock, GuestMemory::new(BASE, 0x100000000))
    }

    #[test]
    fn test_guest_memory_basic() {
        let (_lock, mem) = mem();
        mem.map(BASE, 0x1000, PROT_READ | PROT_WRITE).unwrap();
        mem.write(BASE, b"hello").unwrap();
        let mut buf = [0u8; 5];
        mem.read(BASE, &mut buf).unwrap();
        assert_eq!(&buf, b"hello");
    }

    #[test]
    fn test_guest_memory_read_write_u64() {
        let (_lock, mem) = mem();
        mem.map(BASE, 0x1000, PROT_READ | PROT_WRITE).unwrap();
        mem.write_u64(BASE, 0xdeadbeefcafebabe).unwrap();
        assert_eq!(mem.read_u64(BASE).unwrap(), 0xdeadbeefcafebabe);
    }

    #[test]
    fn test_guest_memory_protection() {
        let (_lock, mem) = mem();
        mem.map(BASE, 0x1000, PROT_READ).unwrap();
        assert!(mem.write(BASE, b"x").is_err());
        let mut buf = [0u8; 1];
        assert!(mem.read(BASE, &mut buf).is_ok());
    }

    #[test]
    fn test_map_anon_allocates_and_avoids_regions() {
        let (_lock, mem) = mem();
        let a = mem.map_anon(0x1000, PROT_READ | PROT_WRITE, BASE).unwrap();
        assert_eq!(a, BASE);
        let b = mem.map_anon(0x1000, PROT_READ | PROT_WRITE, 0).unwrap();
        assert_ne!(a, b);
        assert!(b >= a + 0x1000);
        mem.write(b, b"b").unwrap();
        let mut buf = [0u8; 1];
        mem.read(b, &mut buf).unwrap();
        assert_eq!(&buf, b"b");
    }

    #[test]
    fn test_map_anon_hint_inside_region_advances() {
        let (_lock, mem) = mem();
        mem.map(BASE, 0x2000, PROT_READ | PROT_WRITE).unwrap();
        let a = mem.map_anon(0x1000, PROT_READ | PROT_WRITE, BASE + 0x800).unwrap();
        assert_eq!(a, BASE + 0x2000);
    }

    #[test]
    fn test_unmap_partial_splits_region() {
        let (_lock, mem) = mem();
        mem.map(BASE, 0x3000, PROT_READ | PROT_WRITE).unwrap();
        mem.unmap(BASE, 0x1000).unwrap();
        let mut b = [0u8];
        assert!(mem.read(BASE, &mut b).is_err());
        assert!(mem.read(BASE + 0x2000, &mut b).is_ok());
        mem.write(BASE + 0x1000, b"x").unwrap();
    }

    #[test]
    fn test_protect_partial_splits_region() {
        let (_lock, mem) = mem();
        mem.map(BASE, 0x2000, PROT_READ | PROT_WRITE).unwrap();
        mem.protect(BASE, 0x1000, PROT_READ).unwrap();
        assert!(mem.write(BASE, b"x").is_err());
        let mut b = [0u8];
        assert!(mem.read(BASE, &mut b).is_ok());
        // Outra página continua gravável.
        mem.write(BASE + 0x1000, b"y").unwrap();
        // Proteção de range não mapeado retorna ENOMEM.
        mem.protect(BASE + 0x2000, 0x1000, PROT_READ).unwrap_err();
        // Volta a RW e escreve.
        mem.protect(BASE, 0x1000, PROT_READ | PROT_WRITE).unwrap();
        mem.write(BASE, b"z").unwrap();
    }

    #[test]
    fn test_map_fixed_replaces_overlap() {
        let (_lock, mem) = mem();
        mem.map(BASE, 0x1000, PROT_READ | PROT_WRITE).unwrap();
        mem.write(BASE, b"old").unwrap();
        mem.map(BASE, 0x1000, PROT_READ | PROT_WRITE).unwrap();
        let mut buf = [0u8; 3];
        mem.read(BASE, &mut buf).unwrap();
        assert_eq!(&buf, b"\0\0\0");
    }

    #[test]
    fn test_map_out_of_range_fails() {
        let (_lock, mem) = mem();
        assert!(mem.map(BASE + 0x100000000, 0x1000, PROT_READ).is_err());
        assert!(mem.map_anon(0x1000, PROT_READ, BASE + 0x100000000).is_err());
    }

    #[test]
    fn test_brk_grow_shrink() {
        let (_lock, mem) = mem();
        mem.init_brk(BASE).unwrap();
        assert_eq!(mem.sys_brk(0).unwrap(), BASE);
        assert_eq!(mem.sys_brk(BASE + 0x2000).unwrap(), BASE + 0x2000);
        mem.write(BASE + 0x1000, b"heap").unwrap();
        let mut buf = [0u8; 4];
        mem.read(BASE + 0x1000, &mut buf).unwrap();
        assert_eq!(&buf, b"heap");
        // Shrink para trás.
        assert_eq!(mem.sys_brk(BASE + 0x1000).unwrap(), BASE + 0x1000);
        assert!(mem.write(BASE + 0x1000, b"x").is_err());
        // Abaixo do mínimo é inválido.
        assert!(mem.sys_brk(BASE - 0x1000).is_err());
    }

    #[test]
    fn test_unmap_out_of_range_fails() {
        let (_lock, mem) = mem();
        assert!(mem.unmap(BASE + 0x100000000, 0x1000).is_err());
        assert!(mem.protect(BASE + 0x100000000, 0x1000, PROT_READ).is_err());
    }
}
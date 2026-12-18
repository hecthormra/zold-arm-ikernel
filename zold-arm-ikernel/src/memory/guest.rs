// SPDX-License-Identifier: GPL-3.0-or-later

//! Gerenciamento de memória virtual do convidado (guest).
//! Mapeia segmentos Mach-O, aloca stack/heap, protege páginas.

use parking_lot::RwLock;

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
    #[error("Erro mmap: {0}")]
    Mmap(String),
}

/// Região de memória mapeada no espaço do guest.
#[derive(Debug)]
struct MappedRegion {
    base: u64,
    size: u64,
    prot: u32,     // PROT_READ | PROT_WRITE | PROT_EXEC
    data: Vec<u8>, // backing storage (simplificado: usamos Vec; mmap real seria nativo)
}

/// Gerenciador de memória virtual do guest.
/// Usa um Vec por região (simplificado); versão real usaria mmap/mprotect nativos.
pub struct GuestMemory {
    regions: RwLock<Vec<MappedRegion>>,
    /// Base do espaço de endereçamento do guest (ex: 0x100000000)
    base_addr: u64,
    /// Tamanho total do espaço (ex: 4GB)
    size: u64,
}

impl GuestMemory {
    /// Cria um novo espaço de memória do guest.
    pub fn new(base_addr: u64, size: u64) -> Self {
        Self {
            regions: RwLock::new(Vec::new()),
            base_addr,
            size,
        }
    }

    /// Mapeia uma região na memória do guest.
    /// `prot`: bits PROT_READ (1), PROT_WRITE (2), PROT_EXEC (4)
    pub fn map(&self, addr: u64, size: u64, prot: u32) -> Result<(), GuestMemError> {
        if size == 0 {
            return Ok(());
        }
        let end = addr.checked_add(size).ok_or(GuestMemError::InvalidAddr(addr))?;
        if end > self.base_addr + self.size {
            return Err(GuestMemError::InvalidAddr(end));
        }

        // Alinhar a página (4KB)
        let page_size = 4096u64;
        let aligned_addr = addr & !(page_size - 1);
        let aligned_end = (end + page_size - 1) & !(page_size - 1);
        let aligned_size = aligned_end - aligned_addr;

        let mut regions = self.regions.write();
        
        // Verificar sobreposição
        for r in regions.iter() {
            let r_end = r.base + r.size;
            if aligned_addr < r_end && aligned_end > r.base {
                return Err(GuestMemError::InvalidAddr(addr));
            }
        }

        // Alocar backing storage
        let data = vec![0u8; aligned_size as usize];
        regions.push(MappedRegion {
            base: aligned_addr,
            size: aligned_size,
            prot,
            data,
        });
        // Manter ordenado por base
        regions.sort_by_key(|r| r.base);
        Ok(())
    }

    /// Desmapeia uma região.
    pub fn unmap(&self, addr: u64, size: u64) -> Result<(), GuestMemError> {
        let mut regions = self.regions.write();
        let end = addr + size;
        regions.retain(|r| {
            let r_end = r.base + r.size;
            !(addr < r_end && end > r.base)
        });
        Ok(())
    }

    /// Altera proteção de uma região.
    pub fn protect(&self, addr: u64, size: u64, prot: u32) -> Result<(), GuestMemError> {
        let mut regions = self.regions.write();
        let end = addr + size;
        for r in regions.iter_mut() {
            let r_end = r.base + r.size;
            if addr <= r.base && end >= r_end {
                r.prot = prot;
            }
        }
        Ok(())
    }

    /// Lê dados da memória do guest.
    pub fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), GuestMemError> {
        let regions = self.regions.read();
        let mut offset = 0;
        while offset < buf.len() {
            let gaddr = addr + offset as u64;
            let mut found = false;
            for r in regions.iter() {
                if r.prot & 1 == 0 { // PROT_READ
                    continue;
                }
                let r_end = r.base + r.size;
                if gaddr >= r.base && gaddr < r_end {
                    let avail = (r_end - gaddr) as usize;
                    let to_copy = avail.min(buf.len() - offset);
                    let src_off = (gaddr - r.base) as usize;
                    buf[offset..offset + to_copy].copy_from_slice(&r.data[src_off..src_off + to_copy]);
                    offset += to_copy;
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(GuestMemError::Unmapped(gaddr));
            }
        }
        Ok(())
    }

    /// Escreve dados na memória do guest.
    pub fn write(&self, addr: u64, buf: &[u8]) -> Result<(), GuestMemError> {
        let mut regions = self.regions.write();
        let mut offset = 0;
        while offset < buf.len() {
            let gaddr = addr + offset as u64;
            let mut found = false;
            for r in regions.iter_mut() {
                if r.prot & 2 == 0 { // PROT_WRITE
                    continue;
                }
                let r_end = r.base + r.size;
                if gaddr >= r.base && gaddr < r_end {
                    let avail = (r_end - gaddr) as usize;
                    let to_copy = avail.min(buf.len() - offset);
                    let dst_off = (gaddr - r.base) as usize;
                    r.data[dst_off..dst_off + to_copy].copy_from_slice(&buf[offset..offset + to_copy]);
                    offset += to_copy;
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(GuestMemError::Protection(gaddr));
            }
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
    /// Útil para patchar instruções svc #0x80 → brk #0x80.
    pub fn exec_regions(&self) -> Vec<(u64, u64)> {
        let regions = self.regions.read();
        regions
            .iter()
            .filter(|r| r.prot & PROT_EXEC != 0)
            .map(|r| (r.base, r.size))
            .collect()
    }
}

/// Constantes de proteção (compatíveis com POSIX mmap)
pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;
pub const PROT_EXEC: u32 = 4;

/// Helper para criar GuestMemory com layout típico iOS (4GB a partir de 0x100000000)
pub fn create_default_guest_memory() -> GuestMemory {
    // iOS usa 0x100000000 (4GB) como base do espaço de usuário em ARM64
    GuestMemory::new(0x100000000, 0x100000000) // 4GB
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_guest_memory_basic() {
        let mem = create_default_guest_memory();
        let addr = 0x100000000;
        mem.map(addr, 0x1000, PROT_READ | PROT_WRITE).unwrap();
        mem.write(addr, b"hello").unwrap();
        let mut buf = [0u8; 5];
        mem.read(addr, &mut buf).unwrap();
        assert_eq!(&buf, b"hello");
    }

    #[test]
    fn test_guest_memory_read_write_u64() {
        let mem = create_default_guest_memory();
        let addr = 0x100000000;
        mem.map(addr, 0x1000, PROT_READ | PROT_WRITE).unwrap();
        mem.write_u64(addr, 0xdeadbeefcafebabe).unwrap();
        let val = mem.read_u64(addr).unwrap();
        assert_eq!(val, 0xdeadbeefcafebabe);
    }

    #[test]
    fn test_guest_memory_protection() {
        let mem = create_default_guest_memory();
        let addr = 0x100000000;
        mem.map(addr, 0x1000, PROT_READ).unwrap();
        // Escrita deve falhar (sem PROT_WRITE)
        assert!(mem.write(addr, b"x").is_err());
        // Leitura deve funcionar
        let mut buf = [0u8; 1];
        assert!(mem.read(addr, &mut buf).is_ok());
    }

    #[test]
    fn test_guest_memory_overlap() {
        let mem = create_default_guest_memory();
        mem.map(0x100000000, 0x1000, PROT_READ | PROT_WRITE).unwrap();
        // Segunda map na mesma região deve falhar
        assert!(mem.map(0x100000000, 0x1000, PROT_READ).is_err());
    }
}
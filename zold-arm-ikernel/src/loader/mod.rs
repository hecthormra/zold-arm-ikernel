// SPDX-License-Identifier: GPL-3.0-or-later

mod error;
pub mod macho;
mod dyld;
mod libsystem_stubs;
mod parser;

pub use error::{MachOError, Result};
pub use libsystem_stubs::{stub_addresses, stub_bytes, stub_len, STUB_BASE};
pub use macho::*;
pub use dyld::load_bundle;
pub use parser::{parse_macho, is_macho, LoadedSegment, LoadedSection, ParsedMachO, MachOParser};
use crate::memory::guest::{GuestMemory, PROT_READ, PROT_WRITE, PROT_EXEC};

pub struct Loader;

impl Loader {
    pub fn new() -> Self {
        Self {}
    }

    pub fn is_macho(data: &[u8]) -> bool {
        parser::is_macho(data)
    }

    pub fn parse(data: &[u8]) -> Result<ParsedMachO> {
        parse_macho(data)
    }

    /// Carrega um Mach-O na memória do guest, mapeando segmentos com permissões corretas.
    /// Retorna o endereço do entry point (base + entryoff).
    pub fn load_into_memory(data: &[u8], mem: &GuestMemory) -> Result<u64> {
        let parsed = Self::parse(data)?;
        
        // Mapear cada segmento
        for seg in &parsed.segments {
            let final_prot = Self::mach_prot_to_host(seg.initprot);
            let write_prot = PROT_READ | PROT_WRITE; // Mapear com escrita para carregar
            // Alinhar endereço e tamanho à página
            let page_size = 4096u64;
            let aligned_addr = seg.vmaddr & !(page_size - 1);
            let aligned_end = (seg.vmaddr + seg.vmsize + page_size - 1) & !(page_size - 1);
            let aligned_size = aligned_end - aligned_addr;
            
            // Mapear com permissão de escrita primeiro
            mem.map(aligned_addr, aligned_size, write_prot)?;
            
            // Copiar dados do arquivo para a memória (se filesize > 0)
            if seg.filesize > 0 {
                let file_off = seg.fileoff as usize;
                let file_end = file_off + seg.filesize as usize;
                if file_end <= data.len() {
                    mem.write(seg.vmaddr, &data[file_off..file_end])?;
                }
            }
            // ZERO-fill para o resto (BSS)
            if seg.vmsize > seg.filesize {
                let zero_start = seg.vmaddr + seg.filesize;
                let zero_size = seg.vmsize - seg.filesize;
                let zeros = vec![0u8; zero_size as usize];
                mem.write(zero_start, &zeros)?;
            }
            
            // Aplicar proteção final
            mem.protect(aligned_addr, aligned_size, final_prot)?;
        }

        // Entry point: se LC_MAIN presente, entryoff é relativo à base do segmento __TEXT
        // Encontrar o segmento __TEXT e somar seu vmaddr ao entryoff
        let entry = if let Some(entryoff) = parsed.entry_point {
            // Procurar segmento __TEXT (primeiro segmento executável)
            let text_vmaddr = parsed.segments.iter()
                .find(|s| s.initprot & 4 != 0) // PROT_EXEC
                .map(|s| s.vmaddr)
                .unwrap_or(0);
            text_vmaddr + entryoff
        } else {
            parsed.header.entry_point()
        };

        Ok(entry)
    }

    /// Converte proteção Mach-O (VM_PROT_*) para proteção host (PROT_*)
    fn mach_prot_to_host(mach_prot: u32) -> u32 {
        let mut prot = 0;
        if mach_prot & 1 != 0 { prot |= PROT_READ; }    // VM_PROT_READ
        if mach_prot & 2 != 0 { prot |= PROT_WRITE; }   // VM_PROT_WRITE
        if mach_prot & 4 != 0 { prot |= PROT_EXEC; }    // VM_PROT_EXECUTE
        prot
    }
}

impl Default for Loader {
    fn default() -> Self {
        Self::new()
    }
}

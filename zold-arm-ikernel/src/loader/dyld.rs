// SPDX-License-Identifier: GPL-3.0-or-later

//! Mini-dyld para carregar um executável iOS com as dylibs do bundle.
//!
//! As dylibs vindas do dyld_shared_cache são imagens já ligadas (sem chained
//! fixups) e são mapeadas nos seus endereços preferenciais (cache). O
//! executável principal normalmente tem `LC_DYLD_CHAINED_FIXUPS`; aplicamos
//! rebases e binds e resolvemos símbolos atravessando as dependências
//! (incluindo cadeias de reexport), como o dyld faria.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::loader::{stub_addresses, stub_bytes, stub_len, STUB_BASE};
use crate::loader::macho::{
    LC_DYLD_CHAINED_FIXUPS, LC_SYMTAB, N_ABS, N_EXT, N_INDR, N_SECT, N_TYPE_MASK, Nlist64,
    SymtabCommand,
};
use crate::loader::parser::{parse_macho, ParsedMachO};
use crate::memory::guest::{GuestMemory, PROT_EXEC, PROT_READ, PROT_WRITE};

/// `DYLD_CHAINED_PTR_64_OFFSET`: alvo é offset em relação à base do imagem.
pub const DYLD_CHAINED_PTR_64_OFFSET: u16 = 6;

/// Imagem carregada (executável ou dylib).
pub struct DyldImage {
    pub data: Vec<u8>,
    pub base: u64,
    pub parsed: ParsedMachO,
    /// Símbolos externos definidos, com `st_value` absoluto (endereço de cache).
    pub symbols: HashMap<String, u64>,
}

struct BundleLoader<'a> {
    mem: &'a GuestMemory,
    bundle_root: &'a Path,
    images: Vec<DyldImage>,
    by_name: HashMap<String, usize>,
    main_idx: usize,
}

fn page_size() -> u64 {
    4096
}

fn mach_prot_to_host(mach_prot: u32) -> u32 {
    let mut prot = 0;
    if mach_prot & 1 != 0 {
        prot |= PROT_READ;
    }
    if mach_prot & 2 != 0 {
        prot |= PROT_WRITE;
    }
    if mach_prot & 4 != 0 {
        prot |= PROT_EXEC;
    }
    prot
}

fn image_base(parsed: &ParsedMachO) -> u64 {
    // O __PAGEZERO tem vmaddr 0; a base é o primeiro segmento real (__TEXT).
    parsed
        .segments
        .iter()
        .find(|s| s.vmaddr != 0)
        .map(|s| s.vmaddr)
        .unwrap_or(0)
}

fn read_cstring(data: &[u8], offset: usize) -> Result<String, String> {
    if offset >= data.len() {
        return Err("cstring fora do arquivo".into());
    }
    let end = data[offset..]
        .iter()
        .position(|&b| b == 0)
        .map(|p| offset + p)
        .ok_or("cstring sem NUL")?;
    std::str::from_utf8(&data[offset..end])
        .map(|s| s.to_string())
        .map_err(|_| "cstring não UTF-8".into())
}

fn with_load_commands(
    data: &[u8],
    mut f: impl FnMut(u32, usize, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    if data.len() < 32 {
        return Err("Mach-O muito curto".into());
    }
    let ncmds = u32::from_le_bytes(data[16..20].try_into().unwrap()) as usize;
    let sizeofcmds = u32::from_le_bytes(data[20..24].try_into().unwrap()) as usize;
    let start = 32usize;
    let end = start
        .checked_add(sizeofcmds)
        .ok_or("overflow sizeofcmds")?;
    if end > data.len() {
        return Err("load commands fora do arquivo".into());
    }
    let mut off = start;
    for _ in 0..ncmds {
        if off + 8 > end {
            return Err("load command truncado".into());
        }
        let cmd = u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
        let cmdsize =
            u32::from_le_bytes(data[off + 4..off + 8].try_into().unwrap()) as usize;
        if cmdsize < 8 || off + cmdsize > end {
            return Err("load command inválido".into());
        }
        f(cmd, cmdsize, &data[off..off + cmdsize])?;
        off += cmdsize;
    }
    Ok(())
}

fn map_image(mem: &GuestMemory, data: &[u8], parsed: &ParsedMachO) -> Result<(), String> {
    let page = page_size();
    for seg in &parsed.segments {
        // __PAGEZERO não é mapeado (vmaddr 0, vmsize 4GB, sem dados).
        if seg.vmaddr == 0 && seg.filesize == 0 {
            continue;
        }
        let aligned_addr = seg.vmaddr & !(page - 1);
        let aligned_end = (seg.vmaddr + seg.vmsize + page - 1) & !(page - 1);
        let size = aligned_end - aligned_addr;
        if size == 0 {
            continue;
        }
        mem.map(aligned_addr, size, PROT_READ | PROT_WRITE)
            .map_err(|e| format!("map {} em 0x{:x}: {:?}", seg.name, aligned_addr, e))?;

        if seg.filesize > 0 {
            let start = seg.fileoff as usize;
            let end = start
                .checked_add(seg.filesize as usize)
                .ok_or("overflow filesize")?;
            if end > data.len() {
                return Err(format!("segmento {} fora do arquivo", seg.name));
            }
            mem.write(seg.vmaddr, &data[start..end])
                .map_err(|e| format!("escrever {} em 0x{:x}: {:?}", seg.name, seg.vmaddr, e))?;
        }
        if seg.vmsize > seg.filesize {
            let zero_start = seg.vmaddr + seg.filesize;
            let zero_size = seg.vmsize - seg.filesize;
            let zeros = vec![0u8; zero_size as usize];
            mem.write(zero_start, &zeros)
                .map_err(|e| format!("zero {} em 0x{:x}: {:?}", seg.name, zero_start, e))?;
        }
        let prot = mach_prot_to_host(seg.initprot);
        mem.protect(aligned_addr, size, prot)
            .map_err(|e| format!("protect {} em 0x{:x}: {:?}", seg.name, aligned_addr, e))?;
    }
    Ok(())
}

/// Descrição resumida de uma entrada da tabela de símbolos, coletada numa
/// primeira passagem para que símbolos `N_INDR` (indiretos/alias) possam ser
/// resolvidos contra o símbolo alvo numa segunda passagem.
struct SymInfo {
    name: String,
    n_type: u8, // tipo mascarado (N_TYPE_MASK)
    n_value: u64,
    external: bool,
    /// Para `N_INDR`, `n_value` é o offset na string table do nome do símbolo
    /// alvo; guardamos o nome já resolvido aqui.
    indr_target: Option<String>,
}

/// Extrai símbolos externos definidos da tabela de símbolos (LC_SYMTAB).
/// Para dylibs do cache, `st_value` é absoluto (endereço de cache).
///
/// Símbolos `N_INDR` (tipo `0x0a | N_EXT`) são aliases: `n_value` é o índice
/// na string table do nome do símbolo alvo (não um endereço). Eles são
/// resolvidos numa segunda passagem, de modo que um import que só exista como
/// indireto (re-export) seja encontrado.
fn parse_symbols(data: &[u8]) -> HashMap<String, u64> {
    let mut out = HashMap::new();
    let mut syms: Vec<SymInfo> = Vec::new();
    let _ = with_load_commands(data, |cmd, _size, payload| {
        if cmd != LC_SYMTAB {
            return Ok(());
        }
        // `payload` é o load command completo, com cmd/cmdsize no início;
        // SymtabCommand também começa com cmd/cmdsize, então lê-se do offset 0.
        if payload.len() < size_of::<SymtabCommand>() {
            return Ok(());
        }
        let symtab: SymtabCommand =
            unsafe { (payload.as_ptr() as *const SymtabCommand).read_unaligned() };
        let symoff = symtab.symoff as usize;
        let nsyms = symtab.nsyms as usize;
        let stroff = symtab.stroff as usize;
        let entry = size_of::<Nlist64>();
        for i in 0..nsyms {
            let off = match symoff.checked_add(i * entry) {
                Some(v) => v,
                None => break,
            };
            if off + entry > data.len() {
                break;
            }
            // SAFETY: acesso alinhado por leitura unaligned dentro do slice.
            let sym: Nlist64 =
                unsafe { (data[off..].as_ptr() as *const Nlist64).read_unaligned() };
            // Entradas de debug (N_STAB) não definem símbolos exportados.
            if sym.n_type & 0xe0 != 0 {
                continue;
            }
            let external = sym.n_type & N_EXT != 0;
            let name = stroff
                .checked_add(sym.n_strx as usize)
                .and_then(|v| read_cstring(data, v).ok())
                .unwrap_or_default();
            let n_type = sym.n_type & N_TYPE_MASK;
            // N_SECT ou N_ABS => definido com endereço. N_UNDF/N_PBUD/N_INDR não.
            let defined = (n_type == N_SECT || n_type == N_ABS) && sym.n_value != 0;
            if external && defined && !name.is_empty() {
                out.entry(name.clone()).or_insert(sym.n_value);
            }
            let indr_target = if n_type == N_INDR {
                stroff
                    .checked_add(sym.n_value as usize)
                    .and_then(|v| read_cstring(data, v).ok())
                    .filter(|s| !s.is_empty())
            } else {
                None
            };
            syms.push(SymInfo {
                name,
                n_type,
                n_value: sym.n_value,
                external,
                indr_target,
            });
        }
        Ok(())
    });
    // Segunda passagem: resolve aliases N_INDR externos seguindo o nome alvo
    // (que pode ser outro N_INDR) até um símbolo definido.
    for s in &syms {
        if !s.external || s.n_type != N_INDR {
            continue;
        }
        let Some(target) = &s.indr_target else {
            continue;
        };
        let mut cur = target.clone();
        let mut visited: HashSet<String> = HashSet::new();
        let mut resolved = None;
        while visited.insert(cur.clone()) {
            if let Some(addr) = out.get(&cur) {
                resolved = Some(*addr);
                break;
            }
            // O alvo pode ser local (não externo) e por isso não estar em `out`.
            if let Some(t) = syms.iter().find(|t| {
                t.name == cur
                    && (t.n_type == N_SECT || t.n_type == N_ABS)
                    && t.n_value != 0
            }) {
                resolved = Some(t.n_value);
                break;
            }
            // Cadeia de indireções: segue o próximo alias.
            if let Some(t) = syms
                .iter()
                .find(|t| t.name == cur && t.n_type == N_INDR)
            {
                match &t.indr_target {
                    Some(next) => {
                        cur = next.clone();
                        continue;
                    }
                    None => break,
                }
            }
            break;
        }
        if let Some(addr) = resolved {
            if !s.name.is_empty() {
                out.entry(s.name.clone()).or_insert(addr);
            }
        }
    }
    out
}

fn has_chained_fixups(data: &[u8]) -> Result<Option<(usize, usize)>, String> {
    let mut found = None;
    with_load_commands(data, |cmd, _size, payload| {
        if cmd == LC_DYLD_CHAINED_FIXUPS {
            // linkedit_data_command: cmd/cmdsize no início, depois dataoff/datasize.
            if payload.len() < 16 {
                return Err("LC_DYLD_CHAINED_FIXUPS truncado".into());
            }
            let dataoff = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as usize;
            let datasize =
                u32::from_le_bytes(payload[12..16].try_into().unwrap()) as usize;
            found = Some((dataoff, datasize));
        }
        Ok(())
    })?;
    Ok(found)
}

struct ImportEntry {
    lib_ordinal: i32,
    name: String,
}

fn parse_imports(
    data: &[u8],
    dataoff: usize,
    imports_offset: usize,
    symbols_offset: usize,
    count: u32,
    format: u32,
) -> Result<Vec<ImportEntry>, String> {
    let mut out = Vec::new();
    match format {
        1 => {
            // dyld_chained_import: lib_ordinal u8, weak u8, name_offset u23
            for i in 0..count as usize {
                let off = dataoff
                    .checked_add(imports_offset)
                    .and_then(|v| v.checked_add(i * 4))
                    .ok_or("overflow imports")?;
                if off + 4 > data.len() {
                    return Err("entrada de import truncada".into());
                }
                let w = u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
                let lib_ordinal = (w as i8) as i32;
                let name_offset = ((w >> 9) & 0x7fffff) as usize;
                let name_off = dataoff
                    .checked_add(symbols_offset)
                    .and_then(|v| v.checked_add(name_offset))
                    .ok_or("overflow símbolos")?;
                let name = read_cstring(data, name_off)?;
                out.push(ImportEntry {
                    lib_ordinal,
                    name,
                });
            }
        }
        _ => return Err(format!("imports_format {} não suportado", format)),
    }
    let _ = (count, format);
    Ok(out)
}

fn resolve_in(
    images: &[DyldImage],
    by_name: &HashMap<String, usize>,
    idx: usize,
    name: &str,
    visited: &mut HashSet<usize>,
) -> Result<u64, String> {
    if let Some(addr) = images[idx].symbols.get(name) {
        return Ok(*addr);
    }
    if !visited.insert(idx) {
        return Err(format!("ciclo ao resolver {}", name));
    }
    for dep in &images[idx].parsed.dylibs {
        if let Some(&di) = by_name.get(dep) {
            if let Ok(addr) = resolve_in(images, by_name, di, name, visited) {
                eprintln!("resolve_in: {} -> 0x{:x} (dep idx {})", name, addr, di);
                return Ok(addr);
            }
        }
    }
    eprintln!("resolve_in: {} -> NÃO ENCONTRADO", name);
    Err(format!("símbolo {} não encontrado", name))
}

fn resolve_import(
    images: &[DyldImage],
    by_name: &HashMap<String, usize>,
    current: usize,
    lib_ordinal: i32,
    name: &str,
) -> Result<u64, String> {
    let start = if lib_ordinal == 0 {
        current
    } else {
        let dep = images[current]
            .parsed
            .dylibs
            .get((lib_ordinal - 1) as usize)
            .ok_or_else(|| format!("ordinal de biblioteca {} inválido", lib_ordinal))?;
        *by_name
            .get(dep)
            .ok_or_else(|| format!("dependência {} não carregada", dep))?
    };
    let mut visited = HashSet::new();
    resolve_in(images, by_name, start, name, &mut visited)
}

fn apply_image_fixups(
    mem: &GuestMemory,
    images: &[DyldImage],
    by_name: &HashMap<String, usize>,
    idx: usize,
    stub_addr: u64,
    stub_symbols: &HashMap<String, u64>,
) -> Result<(), String> {
    let img = &images[idx];
    let Some((dataoff, datasize)) = has_chained_fixups(&img.data)? else {
        return Ok(());
    };
    let data = &img.data;
    if dataoff + 28 > data.len() || datasize < 28 {
        return Err("chained fixups truncado".into());
    }
    let mut hdr = [0u32; 7];
        for (i, word) in data[dataoff..dataoff + 28]
            .chunks_exact(4)
            .enumerate()
        {
            hdr[i] = u32::from_le_bytes(word.try_into().unwrap());
        }
        let (
            _version,
            starts_off,
            imports_off,
            symbols_off,
            imports_count,
            imports_format,
            _symbols_format,
        ) = (
            hdr[0], hdr[1], hdr[2], hdr[3], hdr[4], hdr[5], hdr[6],
        );

    let imports = parse_imports(
        data,
        dataoff,
        imports_off as usize,
        symbols_off as usize,
        imports_count,
        imports_format,
    )?;

    let starts_base = dataoff
        .checked_add(starts_off as usize)
        .ok_or("overflow starts")?;
    if starts_base + 4 > data.len() {
        return Err("starts truncado".into());
    }
    let seg_count = u32::from_le_bytes(data[starts_base..starts_base + 4].try_into().unwrap())
        as usize;
    let mut seg_offsets = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let off = starts_base
            .checked_add(4 + i * 4)
            .ok_or("overflow seg offsets")?;
        if off + 4 > data.len() {
            return Err("seg_info_offset truncado".into());
        }
        seg_offsets.push(u32::from_le_bytes(data[off..off + 4].try_into().unwrap()) as usize);
    }

    for (seg_idx, &off) in seg_offsets.iter().enumerate() {
        if off == 0 {
            // Offset 0 = segmento sem fixups (convenção do linker).
            continue;
        }
        let s = starts_base
            .checked_add(off)
            .ok_or("overflow starts_in_segment")?;
        if s + 22 > data.len() {
            return Err("starts_in_segment truncado".into());
        }
        let _size = u32::from_le_bytes(data[s..s + 4].try_into().unwrap());
        let _page_size = u16::from_le_bytes(data[s + 4..s + 6].try_into().unwrap()) as u64;
        let pointer_format =
            u16::from_le_bytes(data[s + 6..s + 8].try_into().unwrap());
        let segment_offset = u64::from_le_bytes(data[s + 8..s + 16].try_into().unwrap());
        let _max_valid_pointer = u32::from_le_bytes(data[s + 16..s + 20].try_into().unwrap());
        let page_count =
            u16::from_le_bytes(data[s + 20..s + 22].try_into().unwrap()) as usize;
        let page_starts_off = s + 22;

        // Localiza o segmento do Mach-O cujo vmaddr - base == segment_offset.
        let seg = img
            .parsed
            .segments
            .iter()
            .find(|sg| sg.vmaddr != 0 && sg.vmaddr.wrapping_sub(img.base) == segment_offset)
            .ok_or_else(|| format!("segmento 0x{:#x} não encontrado", segment_offset))?;

        let file_base = seg.fileoff as usize;
        let mem_base = seg.vmaddr;

        for pg in 0..page_count {
            let ps_off = page_starts_off
                .checked_add(pg * 2)
                .ok_or("overflow page_start")?;
            if ps_off + 2 > data.len() {
                return Err("page_start truncado".into());
            }
            let ps = u16::from_le_bytes(data[ps_off..ps_off + 2].try_into().unwrap()) as usize;
            if ps == 0xffff {
                continue; // página sem fixups
            }
            let mut cursor = ps;
            let mut guard = 0usize;
            loop {
                guard += 1;
                if guard > 1_000_000 {
                    return Err("cadeia de fixups infinita".into());
                }
                let file_pos = file_base
                    .checked_add(cursor)
                    .ok_or("overflow chain file")?;
                let mem_pos = mem_base
                    .checked_add(cursor as u64)
                    .ok_or("overflow chain mem")?;
                if file_pos + 8 > data.len() || mem_pos > u64::MAX - 8 {
                    return Err("chain fora dos limites".into());
                }
                let w = u64::from_le_bytes(data[file_pos..file_pos + 8].try_into().unwrap());
                let next = ((w >> 51) & 0xfff) as usize;

                match pointer_format {
                    DYLD_CHAINED_PTR_64_OFFSET => {
                        let bind = (w >> 63) & 1;
                        if bind != 0 {
                            let ordinal = (w & 0xffffff) as u32;
                            let addend = ((w >> 24) & 0xff) as u64;
                            let imp = imports
                                .get(ordinal as usize)
                                .ok_or_else(|| format!("import {} inválido", ordinal))?;
                            match resolve_import(
                                images,
                                by_name,
                                idx,
                                imp.lib_ordinal,
                                &imp.name,
                            ) {
                                Ok(addr) => {
                                    let target = addr
                                        .checked_add(addend)
                                        .ok_or("overflow bind")?;
                                    mem.write(mem_pos, &target.to_le_bytes())
                                        .map_err(|e| format!("escrever bind: {:?}", e))?;
                                }
                                Err(e) => {
                                    // Símbolo não exportado por nenhuma imagem
                                    // carregada. Tenta um stub de syscall
                                    // conhecido (ex.: _exit, _write); se não
                                    // houver, usa o stub genérico `ret`.
                                    let target = stub_symbols
                                        .get(&imp.name)
                                        .copied()
                                        .unwrap_or(stub_addr);
                                    let _ = mem.write(mem_pos, &target.to_le_bytes());
                                    eprintln!(
                                        "Aviso: bind não resolvido '{}' -> 0x{:x}: {}",
                                        imp.name, target, e
                                    );
                                }
                            }
                        } else {
                            // target 36 bits + high8 = offset relativo à base.
                            let target =
                                (w & 0xffff_ffff_ffff) | (((w >> 36) & 0xff) << 36);
                            let value = img.base + target;
                            mem.write(mem_pos, &value.to_le_bytes())
                                .map_err(|e| format!("escrever rebase: {:?}", e))?;
                        }
                    }
                    other => {
                        return Err(format!(
                            "pointer_format {} não suportado (segmento {})",
                            other, seg_idx
                        ));
                    }
                }

                if next == 0 {
                    break;
                }
                // `next` está em unidades de 4 bytes; as entradas de 64 bits
                // estão a 8 bytes, então next=2 corresponde à entrada seguinte.
                cursor = cursor
                    .checked_add(next * 4)
                    .ok_or("overflow cursor chain")?;
            }
        }
    }
    Ok(())
}

/// Carrega o executável principal e suas dependências do bundle, aplica os
/// chained fixups e retorna o endereço de entry.
/// `stub_addr` é o endereço de um "stub" genérico (`ret`) usado como fallback
/// para binds de símbolos não encontrados. `stub_symbols` mapeia nomes de
/// símbolos conhecidos para endereços de stubs de syscall funcionais.
/// `stub_bytes` contém os bytes de máquina dos stubs, que são mapeados na
/// memória do guest antes de aplicar os fixups.
pub fn load_bundle(
    mem: &GuestMemory,
    main_data: &[u8],
    bundle_root: &Path,
    stub_addr: u64,
    stub_symbols: &HashMap<String, u64>,
    stub_bytes: &[(String, Vec<u8>)],
) -> Result<u64, String> {
    // Mapear os stubs de syscall na memória do guest (executáveis).
    // Mapeia toda a região de uma só vez para evitar que mem.map de um stub
    // sobrescreva (munmap) a página de outro stub vizinho.
    let total_size: u64 = stub_bytes.iter().map(|(_, b)| stub_len(b) as u64).sum();
    mem.map(STUB_BASE, total_size, PROT_READ | PROT_WRITE | PROT_EXEC)
        .map_err(|e| format!("Falha ao mapear região de stubs: {e:?}"))?;
    let mut offset = 0u64;
    for (name, bytes) in stub_bytes.iter() {
        let addr = stub_symbols
            .get(name)
            .copied()
            .unwrap_or_else(|| panic!("stub sem endereço: {name}"));
        debug_assert_eq!(addr, STUB_BASE + offset);
        mem.write(addr, bytes)
            .map_err(|e| format!("Falha ao escrever stub {name}: {e:?}"))?;
        offset += stub_len(bytes) as u64;
    }

    let mut loader = BundleLoader {
        mem,
        bundle_root,
        images: Vec::new(),
        by_name: HashMap::new(),
        main_idx: 0,
    };
    loader.load(main_data, true, None)?;
    for i in 0..loader.images.len() {
        apply_image_fixups(
            mem,
            &loader.images,
            &loader.by_name,
            i,
            stub_addr,
            stub_symbols,
        )?;
    }
    let main = &loader.images[loader.main_idx];
    let entry_off = main
        .parsed
        .entry_point
        .ok_or("executável principal sem LC_MAIN")?;
    Ok(main.base + entry_off)
}

impl<'a> BundleLoader<'a> {
    fn load(&mut self, data: &[u8], is_main: bool, rel_path: Option<&str>) -> Result<usize, String> {
        let parsed = parse_macho(data).map_err(|e| format!("parse Mach-O: {:?}", e))?;
        let base = image_base(&parsed);
        map_image(self.mem, data, &parsed)?;
        let symbols = parse_symbols(data);
        let idx = self.images.len();
        self.images.push(DyldImage {
            data: data.to_vec(),
            base,
            parsed,
            symbols,
        });
        // Usa install_name do Mach-O; se não houver (ex.: imagem extraída do
        // dyld_shared_cache sem LC_ID_DYLIB), usa o caminho relativo como chave.
        // Registra AMBOS: o install_name (quando confiável) e o caminho relativo
        // (o nome que dependentes usam em LC_LOAD_DYLIB). Isso protege contra
        // install_name corrompido no dyld_shared_cache reconstruído.
        let install_name = self.images[idx]
            .parsed
            .install_name
            .clone();
        let rel_key = rel_path.map(|p| format!("/{}", p));
        if let Some(name) = &install_name {
            self.by_name.entry(name.clone()).or_insert(idx);
        }
        if let Some(name) = &rel_key {
            self.by_name.entry(name.clone()).or_insert(idx);
        }
        if is_main {
            self.main_idx = idx;
        }
        let deps = self.images[idx].parsed.dylibs.clone();
        for dep in deps {
            if self.by_name.contains_key(&dep) {
                continue;
            }
            let rel = dep.trim_start_matches('/');
            let path = self.bundle_root.join(rel);
            match fs::read(&path) {
                Ok(dep_data) => {
                    let _ = self.load(&dep_data, false, Some(rel));
                }
                Err(_) => {
                    // Dylib não encontrada no bundle (ex.: imagem só existe
                    // dentro do dyld_shared_cache). Símbolos que dependam
                    // dela não serão resolvidos, mas o carregamento continua
                    // para dylibs disponíveis.
                    eprintln!("Aviso: dylib não encontrada: {}", dep);
                }
            }
        }
        Ok(idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::macho::{
        CPU_TYPE_ARM64, FT_EXECUTE, MachHeader64, MH_MAGIC_64_LE, Nlist64, SymtabCommand,
    };
    /// Constrói um Mach-O mínimo com LC_SYMTAB padrão (24 bytes) contendo:
    ///  - `_memcpy` definido (N_SECT|N_EXT) em 0x180000000
    ///  - `_strcpy` indireto (N_INDR|N_EXT); n_value aponta na string table
    ///    para o nome do alvo (`_memcpy`)
    ///
    /// Espera-se que ambos resolvam para 0x180000000.
    fn build_macho_with_symtab() -> Vec<u8> {
        let mut buf = Vec::new();
        let st_size = std::mem::size_of::<SymtabCommand>();
        const NL_SIZE: usize = std::mem::size_of::<Nlist64>();

        let header = MachHeader64 {
            magic: MH_MAGIC_64_LE,
            cputype: CPU_TYPE_ARM64,
            cpusubtype: 0,
            filetype: FT_EXECUTE,
            ncmds: 1,
            sizeofcmds: st_size as u32,
            flags: 0,
            reserved: 0,
        };
        buf.extend_from_slice(unsafe {
            std::slice::from_raw_parts(&header as *const MachHeader64 as *const u8, MachHeader64::SIZE)
        });

        // String table começa com NUL: offset 0 = "", 1 = "_memcpy", 9 = "_strcpy".
        let strtab = b"\0_memcpy\0_strcpy\0";
        // Layout: header[0..32] | symtab cmd[32..56] | symbols[56..104] | strtab[104..121]
        let symoff = 32 + st_size; // 56
        let stroff = symoff + (3 * NL_SIZE); // 56+48 = 104

        let symtab = SymtabCommand {
            cmd: LC_SYMTAB,
            cmdsize: st_size as u32,
            symoff: symoff as u32,
            nsyms: 3,
            stroff: stroff as u32,
            strsize: strtab.len() as u32,
        };
        buf.extend_from_slice(unsafe {
            std::slice::from_raw_parts(&symtab as *const SymtabCommand as *const u8, st_size)
        });

        // nlist64: n_strx, n_type, n_sect, n_desc, n_value (16 bytes, packed)
        let nlist = |strx: u32, n_type: u8, n_sect: u8, n_desc: u16, n_value: u64| {
            let mut b = [0u8; NL_SIZE];
            b[0..4].copy_from_slice(&strx.to_le_bytes());
            b[4] = n_type;
            b[5] = n_sect;
            b[6..8].copy_from_slice(&n_desc.to_le_bytes());
            b[8..16].copy_from_slice(&n_value.to_le_bytes());
            b
        };
        // idx 0: local, não externo -> ignorado
        buf.extend_from_slice(&nlist(0, 0, 0, 0, 0));
        // idx 1: _memcpy definido (nome no offset 1 da string table)
        buf.extend_from_slice(&nlist(1, N_SECT | N_EXT, 1, 0, 0x1800_0000));
        // idx 2: _strcpy (nome em +9), alias N_INDR -> "_memcpy" (offset 1)
        buf.extend_from_slice(&nlist(9, N_INDR | N_EXT, 0, 0, 1));

        buf.extend_from_slice(strtab);
        buf
    }

    #[test]
    fn test_parse_symbols_resolves_nindr_alias() {
        let data = build_macho_with_symtab();
        let symbols = parse_symbols(&data);

        assert_eq!(symbols.get("_memcpy"), Some(&0x1800_0000));
        // _strcpy é N_INDR alias para _memcpy: deve resolver ao mesmo endereço.
        assert_eq!(symbols.get("_strcpy"), Some(&0x1800_0000));
        // Símbolo local/índice 0 não deve aparecer.
        assert!(!symbols.contains_key(""));
    }
}

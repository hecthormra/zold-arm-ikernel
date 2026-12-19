// SPDX-License-Identifier: GPL-3.0-or-later

//! Inventário de pacotes de userland (bundle) iOS: dylibs/executáveis Mach-O,
//! install names e dependências resolvidas.
//!
//! Este módulo não carrega nem linka nada; ele só enumera um diretório de
//! um bundle (por exemplo, os dylibs extraídos do dyld_shared_cache) e
//! verifica que cada LC_LOAD_DYLIB tem um par correspondente. O mapa/
//! rebind experimental está em `crate::loader::dyld` (mini-dyld parcial).

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::loader::{is_macho, parse_macho};

#[derive(Debug, Clone)]
pub struct BundleFile {
    /// Caminho relativo à raiz do bundle, com `/`.
    pub path: String,
    pub filetype: u32,
    pub install_name: Option<String>,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingDependency {
    pub from: String,
    pub dependency: String,
}

#[derive(Debug)]
pub struct BundleManifest {
    pub root: String,
    pub files: Vec<BundleFile>,
    pub missing: Vec<MissingDependency>,
}

impl BundleManifest {
    /// Procura o arquivo cujo install name ou nome de arquivo coincide.
    pub fn resolve(&self, dependency: &str) -> Option<&BundleFile> {
        self.files
            .iter()
            .find(|f| f.install_name.as_deref() == Some(dependency))
            .or_else(|| {
                self.files.iter().find(|f| {
                    Path::new(&f.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        == Some(dependency)
                })
            })
    }

    pub fn missing_count(&self) -> usize {
        self.missing.len()
    }
}

/// Escaneia `root` recursivamente e monta o inventário.
///
/// Arquivos não-Mach-O são ignorados; links simbólicos também (para não
/// seguir loops). Um Mach-O malformado ou de outra arquitetura é erro.
pub fn scan(root: &Path) -> std::io::Result<BundleManifest> {
    let root = root.canonicalize()?;
    let mut files = Vec::new();
    collect_macho(&root, &root, &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut missing = Vec::new();
    for file in &files {
        for dependency in &file.dependencies {
            if !files.iter().any(|candidate| {
                candidate.install_name.as_deref() == Some(dependency.as_str())
                    || Path::new(&candidate.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        == Some(dependency.as_str())
            }) {
                missing.push(MissingDependency {
                    from: file.path.clone(),
                    dependency: dependency.clone(),
                });
            }
        }
    }
    missing.sort_by(|a, b| (a.from.as_str(), a.dependency.as_str()).cmp(&(b.from.as_str(), b.dependency.as_str())));

    Ok(BundleManifest {
        root: root.to_string_lossy().into_owned(),
        files,
        missing,
    })
}

fn collect_macho(
    root: &Path,
    dir: &Path,
    out: &mut Vec<BundleFile>,
) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            collect_macho(root, &path, out)?;
        } else if file_type.is_file() {
            let data = fs::read(&path)?;
            if !is_macho(&data) {
                continue;
            }
            let parsed = parse_macho(&data).map_err(|e| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("{}: {e}", path.display()),
                )
            })?;
            out.push(BundleFile {
                path: path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
                filetype: parsed.header.filetype,
                install_name: parsed.install_name,
                dependencies: parsed.dylibs,
            });
        }
    }
    Ok(())
}

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Serializa o inventário como JSON (sem dependências externas).
pub fn to_json(manifest: &BundleManifest) -> String {
    let mut out = String::new();
    out.push_str("{\n  \"format\": \"zold-bundle-v1\",\n  \"root\": ");
    push_json_string(&mut out, &manifest.root);
    out.push_str(",\n  \"files\": [");
    for (i, file) in manifest.files.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("\n    {\"path\": ");
        push_json_string(&mut out, &file.path);
        out.push_str(", \"filetype\": ");
        out.push_str(&file.filetype.to_string());
        out.push_str(", \"install_name\": ");
        match &file.install_name {
            Some(name) => push_json_string(&mut out, name),
            None => out.push_str("null"),
        }
        out.push_str(", \"dependencies\": [");
        for (j, dependency) in file.dependencies.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            push_json_string(&mut out, dependency);
        }
        out.push_str("]}");
    }
    out.push_str("\n  ],\n  \"missing\": [");
    for (i, missing) in manifest.missing.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("\n    {\"from\": ");
        push_json_string(&mut out, &missing.from);
        out.push_str(", \"dependency\": ");
        push_json_string(&mut out, &missing.dependency);
        out.push('}');
    }
    out.push_str("\n  ]\n}\n");
    out
}

#[cfg(test)]
static NEXT_TEST_ID: AtomicU32 = AtomicU32::new(0);

#[cfg(test)]
fn temp_bundle(tag: &str) -> std::path::PathBuf {
    let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
    let mut dir = std::env::temp_dir();
    dir.push(format!("zold_bundle_{}_{}_{}", tag, std::process::id(), id));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
const LC_SEGMENT_64: u32 = 0x19;
#[cfg(test)]
const LC_ID_DYLIB: u32 = 0x0d;
#[cfg(test)]
const LC_LOAD_DYLIB: u32 = 0x0c;

/// Mach-O 64 ARM64 mínimo de dylib: um segmento __TEXT vazio + LC_ID_DYLIB
/// e LC_LOAD_DYLIB. Suficiente para o parser/inventário.
#[cfg(test)]
fn macho_dylib(install: &str, dependencies: &[&str]) -> Vec<u8> {
    let mut cmds: Vec<u8> = Vec::new();

    let mut segment = vec![0u8; 72];
    segment[0..4].copy_from_slice(&LC_SEGMENT_64.to_le_bytes());
    segment[4..8].copy_from_slice(&72u32.to_le_bytes());
    let mut segname = [0u8; 16];
    segname[..7].copy_from_slice(b"__TEXT\0");
    segment[8..24].copy_from_slice(&segname);
    segment[24..32].copy_from_slice(&0u64.to_le_bytes());
    segment[32..40].copy_from_slice(&0u64.to_le_bytes());
    segment[40..48].copy_from_slice(&0u64.to_le_bytes());
    segment[48..56].copy_from_slice(&0u64.to_le_bytes());
    segment[56..60].copy_from_slice(&7u32.to_le_bytes());
    segment[60..64].copy_from_slice(&7u32.to_le_bytes());
    segment[64..68].copy_from_slice(&0u32.to_le_bytes());
    segment[68..72].copy_from_slice(&0u32.to_le_bytes());
    cmds.extend_from_slice(&segment);

    fn push_dylib(cmds: &mut Vec<u8>, cmd: u32, name: &str) {
        let mut body = Vec::new();
        body.extend_from_slice(name.as_bytes());
        body.push(0);
        let total = 24 + body.len();
        let padded = (total + 7) & !7;
        let mut command = vec![0u8; padded];
        command[0..4].copy_from_slice(&cmd.to_le_bytes());
        command[4..8].copy_from_slice(&(padded as u32).to_le_bytes());
        command[8..12].copy_from_slice(&24u32.to_le_bytes());
        command[24..24 + body.len()].copy_from_slice(&body);
        cmds.extend_from_slice(&command);
    }

    push_dylib(&mut cmds, LC_ID_DYLIB, install);
    for dependency in dependencies {
        push_dylib(&mut cmds, LC_LOAD_DYLIB, dependency);
    }

    let mut out = Vec::new();
    out.extend_from_slice(&0xfeedfacf_u32.to_le_bytes()); // MH_MAGIC_64 LE
    out.extend_from_slice(&0x0100000cu32.to_le_bytes()); // CPU_TYPE_ARM64
    out.extend_from_slice(&0u32.to_le_bytes()); // cpusubtype
    out.extend_from_slice(&6u32.to_le_bytes()); // MH_DYLIB
    out.extend_from_slice(&((2 + dependencies.len()) as u32).to_le_bytes());
    out.extend_from_slice(&(cmds.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // flags
    out.extend_from_slice(&0u32.to_le_bytes()); // reserved
    out.extend_from_slice(&cmds);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_resolves_dependencies() {
        let dir = temp_bundle("resolve");
        fs::write(dir.join("libB.dylib"), macho_dylib("libB.dylib", &[])).unwrap();
        fs::write(
            dir.join("libA.dylib"),
            macho_dylib("libA.dylib", &["libB.dylib"]),
        )
        .unwrap();

        let manifest = scan(&dir).unwrap();
        assert_eq!(manifest.files.len(), 2);
        assert!(manifest.missing.is_empty());

        let a = manifest
            .files
            .iter()
            .find(|f| f.install_name.as_deref() == Some("libA.dylib"))
            .unwrap();
        assert_eq!(a.dependencies, vec!["libB.dylib"]);
        assert!(manifest.resolve("libB.dylib").is_some());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scan_reports_missing_dependency() {
        let dir = temp_bundle("missing");
        fs::write(
            dir.join("libC.dylib"),
            macho_dylib("libC.dylib", &["libMissing.dylib"]),
        )
        .unwrap();

        let manifest = scan(&dir).unwrap();
        assert_eq!(manifest.files.len(), 1);
        assert_eq!(manifest.missing.len(), 1);
        assert_eq!(manifest.missing[0].from, "libC.dylib");
        assert_eq!(manifest.missing[0].dependency, "libMissing.dylib");

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scan_skips_non_macho_and_nested_files() {
        let dir = temp_bundle("nested");
        fs::write(dir.join("readme.txt"), "não é Mach-O").unwrap();
        fs::create_dir(dir.join("sub")).unwrap();
        fs::write(
            dir.join("sub/libD.dylib"),
            macho_dylib("libD.dylib", &[]),
        )
        .unwrap();

        let manifest = scan(&dir).unwrap();
        assert_eq!(manifest.files.len(), 1);
        assert_eq!(manifest.files[0].path, "sub/libD.dylib");
        assert!(manifest.missing.is_empty());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn json_has_files_and_missing() {
        let dir = temp_bundle("json");
        fs::write(
            dir.join("libE.dylib"),
            macho_dylib("libE.dylib", &["libMissing.dylib"]),
        )
        .unwrap();

        let manifest = scan(&dir).unwrap();
        let json = to_json(&manifest);
        assert!(json.contains("\"format\": \"zold-bundle-v1\""));
        assert!(json.contains("libMissing.dylib"));
        assert!(json.contains("\"missing\""));

        fs::remove_dir_all(dir).unwrap();
    }
}
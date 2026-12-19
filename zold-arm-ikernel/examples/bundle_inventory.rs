// SPDX-License-Identifier: GPL-3.0-or-later

//! Inventário de um bundle de userland iOS (dylibs/executáveis Mach-O).
//!
//! Uso:
//!   cargo run --example bundle_inventory -- <diretorio> [--json]
//!
//! Sai com 0 se não há dependências faltando e 1 se há (ou se o scan falha).

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(dir) = args.next() else {
        eprintln!("uso: bundle_inventory <diretorio> [--json]");
        return ExitCode::from(2);
    };
    let json = args.any(|arg| arg == "--json");

    match zold_arm_ikernel::bundle::scan(Path::new(&dir)) {
        Ok(manifest) => {
            if json {
                print!("{}", zold_arm_ikernel::bundle::to_json(&manifest));
            } else {
                println!("bundle: {}", manifest.root);
                println!("files: {}", manifest.files.len());
                for file in &manifest.files {
                    println!(
                        "{}\ttype={}\tinstall={:?}\tdeps={:?}",
                        file.path, file.filetype, file.install_name, file.dependencies
                    );
                }
                println!("missing: {}", manifest.missing.len());
                for item in &manifest.missing {
                    println!("  {} -> {}", item.from, item.dependency);
                }
            }
            if manifest.missing.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(err) => {
            eprintln!("erro ao escanear {dir}: {err}");
            ExitCode::from(1)
        }
    }
}
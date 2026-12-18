// SPDX-License-Identifier: GPL-3.0-or-later

// Build script para compilar assembly ARM64

fn main() {
    // Compilar trampoline assembly para ARM64
    #[cfg(target_arch = "aarch64")]
    {
        let asm_path = "src/runtime/arch/aarch64_trampoline.S";
        cc::Build::new()
            .file(asm_path)
            .compile("trampoline");
        println!("cargo:rerun-if-changed={}", asm_path);
    }
    
    // Para outras arquiteturas, avisar
    #[cfg(not(target_arch = "aarch64"))]
    {
        println!("cargo:warning=Trampoline assembly apenas para ARM64; build host não incluirá");
    }
    
    println!("cargo:rerun-if-changed=src/runtime/arch/aarch64_trampoline.S");
}
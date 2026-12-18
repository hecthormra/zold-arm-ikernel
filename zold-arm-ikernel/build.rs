// SPDX-License-Identifier: GPL-3.0-or-later

// Build script para compilar assembly ARM64

fn main() {
    // Verificar arquitetura alvo (para cross-compilação usar env var)
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    
    if target_arch == "aarch64" && target_os == "android" {
        // Cross-compilando para Android ARM64
        let ndk_path = std::env::var("ANDROID_NDK_HOME")
            .or_else(|_| std::env::var("ANDROID_NDK_ROOT"))
            .unwrap_or_else(|_| "/opt/android-sdk/ndk/26.1.10909125".to_string());
        
        let clang_path = format!(
            "{}/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang",
            ndk_path
        );
        
        let asm_path = "src/runtime/arch/aarch64_trampoline.S";
        cc::Build::new()
            .compiler(&clang_path)
            .file(asm_path)
            .flag("-fPIC")
            .compile("trampoline");
        println!("cargo:rerun-if-changed={}", asm_path);
        println!("cargo:rustc-link-search=native={}/toolchains/llvm/prebuilt/linux-x86_64/aarch64-linux-android/lib", ndk_path);
        println!("cargo:rustc-link-arg=-fPIC");
    } else if target_arch == "aarch64" {
        // Native aarch64 build
        let asm_path = "src/runtime/arch/aarch64_trampoline.S";
        cc::Build::new()
            .file(asm_path)
            .flag("-fPIC")
            .compile("trampoline");
        println!("cargo:rerun-if-changed={}", asm_path);
        println!("cargo:rustc-link-arg=-fPIC");
    } else {
        println!("cargo:warning=Trampoline assembly apenas para ARM64; target={}/{} não incluirá", target_arch, target_os);
    }
    
    println!("cargo:rerun-if-changed=src/runtime/arch/aarch64_trampoline.S");
}
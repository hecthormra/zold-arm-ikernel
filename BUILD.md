# Como Compilar o ZOLD ARM

Este documento descreve como compilar os dois projetos do ZOLD ARM:
- `zold-arm-ikernel` — runtime em Rust (substitui o XNU)
- `zold-ios-arm` — aplicativo Android em Kotlin

## Pré-requisitos

### Para zold-arm-ikernel (Rust)

- **Rust** (via rustup): https://rustup.rs/
- Target ARM64 Android: `rustup target add aarch64-linux-android`
- Android NDK (para linker Android): https://developer.android.com/ndk

### Para zold-ios-arm (Android/Kotlin)

- **Android Studio** ou **Android SDK Command-line Tools**
- **JDK 17** ou superior
- Android SDK API 34 (compileSdk)
- Android NDK (side-by-side ou cmake)

---

## 1. Compilar zold-arm-ikernel (Rust)

### 1.1 Build rápido (host, apenas para testar)

```bash
cd zold-arm-ikernel
cargo build
```

### 1.2 Build para Android ARM64

Você precisa do Android NDK. Crie um arquivo `.cargo/config.toml` na raiz do projeto:

```toml
[target.aarch64-linux-android]
linker = "/caminho/para/ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android34-clang"
```

Em seguida:

```bash
cd zold-arm-ikernel
cargo build --target aarch64-linux-android --release
```

O binário será gerado em:
```
target/aarch64-linux-android/release/zold-arm-ikernel
```

### 1.3 Executar testes

```bash
cd zold-arm-ikernel
cargo test
```

Resultado esperado: **26 testes passando** (parser Mach-O, trap dispatcher, backend gráfico, monitor de recursos).

---

## 2. Compilar zold-ios-arm (Android APK)

### 2.1 Via Gradle Wrapper (recomendado)

```bash
cd zold-ios-arm
./gradlew assembleDebug
```

O APK será gerado em:
```
app/build/outputs/apk/debug/app-debug.apk
```

### 2.2 Build release (para distribuição)

```bash
cd zold-ios-arm
./gradlew assembleRelease
```

O APK release será gerado em:
```
app/build/outputs/apk/release/app-release.apk
```

> **Nota:** Para assinar o APK release, configure um keystore em `app/build.gradle.kts` ou use `./gradlew signRelease`.

### 2.3 Instalar no dispositivo (Moto G35 5G)

```bash
# Habilitar USB debugging no dispositivo primeiro
adb install app/build/outputs/apk/debug/app-debug.apk
```

---

## 3. Estrutura dos Projetos

```
zold-arm-ikernel/
├── Cargo.toml
├── src/
│   ├── lib.rs          # Módulos públicos
│   ├── main.rs         # Entry point do ikernel
│   ├── loader/         # Parser Mach-O (etapa 4)
│   ├── darwin/         # Interfaces Darwin (etapa 6)
│   │   ├── bsd.rs      # Syscalls BSD (exit, read, write, close, getpid)
│   │   └── mach.rs     # Traps Mach (msg, port allocate/deallocate)
│   ├── bsd/            # Stub POSIX/BSD
│   ├── mach/           # Stub Mach IPC
│   ├── runtime/        # Runtime ARM64 (etapa 3)
│   │   ├── mod.rs      # Runtime, TrapDispatcher, GuestProcess, SharedArena
│   │   ├── trap.rs     # Dispatch svc #0x80
│   │   ├── process.rs  # Gerenciamento de processos convidados
│   │   └── shm.rs      # Arena de memória compartilhada
│   ├── memory/         # Stub gerenciamento de memória
│   ├── process/        # Stub processos
│   ├── graphics/       # Backend gráfico (etapa 7)
│   │   └── mod.rs      # Vulkan → OpenGL ES → CPU fallback
│   ├── android/        # Stub integração Android
│   ├── monitor.rs      # Métricas RAM/CPU/GPU (etapa 9)
│   └── compat.rs       # Testes de compatibilidade (etapa 5)

zold-ios-arm/
├── build.gradle.kts
├── settings.gradle.kts
└── app/
    ├── build.gradle.kts
    ├── src/main/
    │   ├── AndroidManifest.xml
    │   ├── java/com/zold/iosarm/
    │   │   ├── MainActivity.kt      # Tela principal (etapa 8)
    │   │   ├── IkernelService.kt    # Serviço Android para ikernel
    │   │   ├── LogEntry.kt          # Modelo de log
    │   │   ├── CompatibleApp.kt     # Modelo de app compatível
    │   │   ├── LogAdapter.kt        # RecyclerView de logs
    │   │   └── AppAdapter.kt        # RecyclerView de apps
    │   └── res/
        │   ├── layout/
        │   │   ├── activity_main.xml
        │   │   ├── item_log.xml
        │   │   └── item_app.xml
        │   └── values/
        │       ├── strings.xml
        │       ├── colors.xml
        │       ├── dimens.xml
        │       └── styles.xml
```

---

## 4. Userland iOS

O ZOLD ARM executa o **userland iOS** (não modificado) sobre Android ARM64. O userland inclui:

- **launchd** — init do iOS
- **SpringBoard** — shell/launcher do iOS
- **Core Animation, Core Graphics, Metal** — gráficos
- **libdyld** — linkedor dinâmico
- **Frameworks Apple** (UIKit, Foundation, etc.)

### Como preparar o userland (inspirado no iDroid `fwprep`)

O iDroid usa `tools/fwprep` (Go) para preparar o firmware. Para o ZOLD ARM, você precisará de um pipeline semelhante:

1. **Baixar IPSW** da Apple (firmware do iPhone)
2. **Extrair** AEA/APFS do IPSW
3. **Preparar dyld shared cache** (rebase em slide 0, reescrever thread-pointer)
4. **Gerar registro IOKit** a partir da device tree
5. **Criar Data volume** (personas, Setup Assistant, etc.)
6. **Registrar jobs launchd**

> **Aviso legal:** O firmware iOS pertence à Apple. O ZOLD ARM **não inclui** código da Apple. O usuário deve obter o firmware legalmente (ex: extraído do próprio dispositivo).

### Arquitetura do userland no ZOLD ARM

```
Android (host)
└── zold-ios-arm (app)
    └── ikernel (binário nativo ARM64)
        └── substitui XNU
            ├── intercepta svc #0x80 via seccomp
            ├── responde BSD syscalls, Mach traps, IPC/MIG
            ├── gerencia processos iOS como processos Linux (fork)
            └── compartilha estado via arena de memória (shm)
                
iOS (guest userland)
├── launchd (PID 1)
├── SpringBoard
├── daemon do sistema
└── apps do usuário (IPA)
```

---

## 5. Executar no Dispositivo (Moto G35 5G)

### 5.1 Preparar o dispositivo

1. Ative **Opções do desenvolvedor** (toque 7x em "Número da versão")
2. Ative **Depuração USB**
3. Conecte via USB ao computador
4. Autorize o computador no dispositivo

### 5.2 Instalar e executar

```bash
# Instalar APK
adb install zold-ios-arm/app/build/outputs/apk/debug/app-debug.apk

# Abrir o app
adb shell am start -n com.zold.iosarm/.MainActivity

# Ver logs
adb logcat | grep -i zold
```

### 5.3 Requisitos do dispositivo (conforme iDroid)

- **CPU:** ARM64 com LSE atomics
- **Kernel:** Linux 4.19+ (sem pointer authentication) ou 5.13+
- **RAM:** 4 GB (experimental), 6 GB recomendado, 8 GB ideal
- **Armazenamento:** 50 GB livre
- **GPU:** Vulkan (aceleração) ou CPU (fallback lento)
- **Android:** 11+

---

## 6. Licença

Todo o código do ZOLD ARM está sob **GPL-3.0-or-later**. Consulte o arquivo `LICENSE` na raiz do repositório.

> O ZOLD ARM **não inclui** firmware, binários, bibliotecas ou código da Apple (XNU, dyld, libdispatch, CoreFoundation, etc.). O userland iOS deve ser obtido legalmente pelo usuário.

---

## 7. Roadmap

| Etapa | Status | Descrição |
|-------|--------|-----------|
| 1 | ✅ | Inspecionar repositório e documentar arquitetura |
| 2 | ✅ | Criar estrutura dos dois projetos |
| 3 | ✅ | Protótipo ARM64 do runtime |
| 4 | ✅ | Parser Mach-O seguro |
| 5 | ✅ | Testes de compatibilidade |
| 6 | ✅ | Interfaces Darwin progressivamente |
| 7 | ✅ | Backend gráfico (Vulkan → OpenGL ES → CPU) |
| 8 | ✅ | Aplicativo Android |
| 9 | ✅ | Medição de RAM, CPU e GPU |
| 10 | ⏳ | Testar no Moto G35 5G |

---

## 8. Suporte

- Repositório: https://github.com/hecthormra/zold-arm-ikernel
- Licença: GPL-3.0-or-later
- Referência arquitetônica: iDroid (tiann/iDroid, GPL-3.0)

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
- Android SDK Platform 35 (compileSdk 35) + Build-Tools correspondente
- Android NDK (side-by-side ou cmake) — necessário quando a integração JNI/nativa for implementada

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
echo 'sdk.dir=/caminho/para/Android/Sdk' > local.properties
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

## 4. Userland iOS (objetivo / não implementado)

O ZOLD ARM **pretende** executar componentes do userland iOS (não modificado) sobre Android ARM64. Isso **não funciona no estado atual** (veja `STATUS.md`). O userland inclui, por exemplo:

- **launchd** — init do iOS
- **SpringBoard** — shell/launcher do iOS
- **Core Animation, Core Graphics, Metal** — gráficos
- **libdyld** — linkedor dinâmico
- **Frameworks Apple** (UIKit, Foundation, etc.)

### Target de fases

- **Marco 1 — iOS 16 real:** userland iOS 16 real + app/processo, em ARM64 nativo em dispositivo Android futuro; qemu é apenas teste/CI. Userland legal, não incluído. Primeiro alvo: CLI `true`/`ls` com bundle pronto (shared cache + libs); sem GUI/launchd ainda.
- **Sem firmware único:** não hardcodar IPSW/versão/kernel; userland como pacote versionado e runtime adaptável. Pipeline de preparação ainda não implementado.
- **iOS 26/27:** depois de iOS 16 estabilizar, via versionamento/plugins; não construir agora.
- **Gap:** o estado atual roda guests sintéticos; dyld/shared cache, libsystem, processos/threads e Mach não estão implementados.

### Como preparar o userland (inspirado no iDroid `fwprep`)

O iDroid usa `tools/fwprep` (Go) para preparar o firmware. Para o ZOLD ARM, será necessário um pipeline semelhante (**ainda não implementado neste repo**). Ele deve gerar um **pacote de userland versionado** (não um firmware único), priorizando iOS 16; iOS 26/27 entram depois. O marco 1 precisa de dyld/shared cache + libsystem + um app/processo, não necessariamente launchd/SpringBoard completo:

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
        └── objetivo: substituir o papel do XNU para o userland convidado
            ├── (planejado) interceptar svc #0x80 via seccomp/trampolim
            ├── (planejado) responder BSD syscalls, Mach traps, IPC/MIG
            ├── (planejado) gerenciar processos iOS como processos Linux
            └── (protótipo) arena de memória compartilhada / métricas

iOS (guest userland) — NÃO incluído neste repositório
├── launchd (PID 1)
├── SpringBoard
├── daemons do sistema
└── apps do usuário (IPA)
```

> **Status atual:** este diagrama descreve a arquitetura-alvo. O código atual não executa userland iOS; valida apenas guests sintéticos em qemu (harness de teste). Veja `STATUS.md`.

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

### 5.4 Validação do guest em qemu-aarch64 (protótipo)

O caminho do guest é validado em userspace ARM64 Linux com qemu-aarch64 (sem dispositivo físico). Requer binutils cross (`aarch64-linux-gnu-as`/`-objcopy`) e o alvo `aarch64-unknown-linux-gnu`:

```bash
cd zold-arm-ikernel

# Guest de syscalls BSD: stack inicial/auxv, identidade, gettimeofday,
# open flags Darwin, symlink/readlink, mkdir, pipe/dup/dup2/fcntl, ioctl.
# Deve imprimir BSDOK e sair com 0.
cargo run --release --example gen_guest_macho -- examples/bsd_guest.s /tmp/bsd_guest.bin
RUSTFLAGS="-C linker=aarch64-linux-gnu-gcc" cargo build --release --target aarch64-unknown-linux-gnu
qemu-aarch64 -L /usr/aarch64-linux-gnu \
  ./target/aarch64-unknown-linux-gnu/release/zold-arm-ikernel --guest /tmp/bsd_guest.bin

# Guest de syscalls de memoria (mmap/mprotect/munmap/brk) -> MEMOK, exit 0
cargo run --release --example gen_mem_macho /tmp/mem_guest.bin
qemu-aarch64 -L /usr/aarch64-linux-gnu \
  ./target/aarch64-unknown-linux-gnu/release/zold-arm-ikernel --guest /tmp/mem_guest.bin
```

# Guest de syscalls de memoria (mmap/mprotect/munmap/brk) -> MEMOK, exit 0
cargo run --release --example gen_mem_macho /tmp/mem_guest.bin
qemu-aarch64 -L /usr/aarch64-linux-gnu \
  ./target/aarch64-unknown-linux-gnu/release/zold-arm-ikernel --guest /tmp/mem_guest.bin

# Teste embutido (hello + instrução ilegal + carry/errno) -> "builtin test: OK"
# Ele roda apenas em host ARM64; sob qemu-aarch64 a validação é real.
qemu-aarch64 -L /usr/aarch64-linux-gnu \
  ./target/aarch64-unknown-linux-gnu/release/zold-arm-ikernel

# Asset embarcado no app (já regenerado com load commands padrão e x16)
qemu-aarch64 -L /usr/aarch64-linux-gnu \
  ./target/aarch64-unknown-linux-gnu/release/zold-arm-ikernel \
  --guest ../zold-ios-arm/app/src/main/assets/mem_guest.bin
```

O guest roda o binário ARM64 do runtime sob qemu; as syscalls Darwin são traduzidas por `Bsd::syscall` e atendidas pelo qemu/Linux. O guest de BSD aceita reexecucao (`mkdir` com `EEXIST`) e remove os arquivos/link no final. O `qemu-aarch64` precisa do sysroot cross (`-L /usr/aarch64-linux-gnu`) quando o binário do runtime é dinamico. O build do alvo `aarch64-unknown-linux-gnu` precisa do linker cruzado `aarch64-linux-gnu-gcc` (o build script injeta flags específicas de AArch64, como `--fix-cortex-a53-843419`), por isso o comando usa `RUSTFLAGS=-C linker=aarch64-linux-gnu-gcc`; um `.cargo/config.toml` local pode configurar esse linker para omitir a variável.

A codificação de `brk #0x80` em AArch64 é `0xd4201000` (imediato nos bits 20:5); `0xd4201001` não é uma codificação válida. O handler de trap e o patch de `svc #0x80` usam `0xd4201000`, e o builtin test verifica que instruções diferentes disso (ex.: `udf`) abortam o guest com pc/instrução/sinal em vez de serem tratadas como syscall.

### 5.5 Bundle/mini-dyld experimental (não é userland real)

O runtime aceita `--bundle <raiz> --main <executavel>` e um carregador experimental (`src/loader/dyld.rs`, `src/bundle/`) mapeia o executável e dylibs de um diretório preparado, resolve algumas dependências/reexports e aplica alguns chained fixups. Isso **não** substitui o dyld real: símbolos indiretos (`N_INDR`) não são resolvidos, não há ObjC/frameworks/Mach IPC e o userland iOS real não é executado. Exemplo de verificação do limite conhecido:

```bash
qemu-aarch64 -L /usr/aarch64-linux-gnu \
  ./target/aarch64-unknown-linux-gnu/release/zold-arm-ikernel \
  --bundle /caminho/do/bundle --main /caminho/do/bundle/bin/ps
# Hoje esperado: erro "símbolo _memcpy não encontrado" (N_INDR não resolvido).
```

---

## 6. Licença

Todo o código do ZOLD ARM está sob **GPL-3.0-or-later**. Consulte o arquivo `LICENSE` na raiz do repositório.

> O ZOLD ARM **não inclui** firmware, binários, bibliotecas ou código da Apple (XNU, dyld, libdispatch, CoreFoundation, etc.). O userland iOS deve ser obtido legalmente pelo usuário.

---

## 8. Roadmap (honesto)

> Os itens marcados como "protótipo" existem como estrutura/código parcial, **não** como runtime iOS funcional. Veja `STATUS.md`.

| Etapa | Status | Descrição |
|-------|--------|-----------|
| 1 | ✅ | Inspecionar repositório e documentar arquitetura |
| 2 | ✅ | Criar estrutura dos dois projetos |
| 3 | 🟡 | Protótipo do runtime ARM64: trampoline, trap `brk #0x80` (encódigo real `0xd4201000`)/SIGTRAP com validação de instrução, ABI `x16` (BSD/Mach) + carry/errno e stack inicial implementados; validados em qemu pelo builtin test (hello/illegal/carry), MEMOK e BSDOK. Execução em dispositivo Android físico: pendente. |
| 4 | 🟡 | Parser Mach-O com validação; `load_into_memory` carrega segmentos em guest memory com mmap/mprotect e copia dados. Carregamento standalone não resolve símbolos/lazy binding. Existe um mini-dyld experimental parcial (bundle/dylibs, alguns chained fixups), mas símbolos indiretos (`N_INDR`) não são resolvidos e `/bin/ps` falha com `_memcpy not found`. |
| 5 | ✅ | Testes unitários (62 no lib + 1 de integração) e guests qemu (builtin test/hello/illegal/carry, MEMOK/BSDOK). |
| 6 | 🟡 | Stubs/parcial de interfaces Darwin: superficie escalar/fd nova implementada e validada em qemu; syscalls não listadas retornam `-ENOSYS`. Sem threads/processos. |
| 7 | ✅ | Seleção de backend gráfico (sem renderizacao/Metal). |
| 8 | 🟡 | App Android de controle: JNI ligado e .so/APK debug compilam; validacao em dispositivo fisico pendente. |
| 9 | ✅ | Metricas em processo ligadas ao runtime. |
| 10 | ⏳ | Testar no Moto G35 5G (depende de integracao real/dispositivo). |

---

## 9. Suporte

- Repositório: https://github.com/hecthormra/zold-arm-ikernel
- Licença: GPL-3.0-or-later
- Referência arquitetônica: iDroid (tiann/iDroid, GPL-3.0)

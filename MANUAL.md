# ZOLD ARM — Especificação do Projeto

> **Nota:** Este arquivo é a especificação/prompt que guiou o desenvolvimento inicial.  
> **Não é um relatório de status.** Para o estado real do código, veja [`STATUS.md`](STATUS.md) e [`README.md`](README.md).

## Visão

**ZOLD ARM** é um projeto experimental (GPL-3.0-or-later) composto por:

- `zold-arm-ikernel`: runtime/camada de compatibilidade (Rust).
- `zold-ios-arm`: aplicativo Android para gerenciar/iniciar o ambiente (Kotlin).

## 1. Objetivo

Criar um ambiente capaz de executar componentes compatíveis do userland iOS sobre Android/Linux ARM64, sem exigir root e sem emulação completa de CPU.

O Android permanece como sistema hospedeiro.

Não confundir execução nativa ARM64 com compatibilidade de APIs: é necessário implementar as interfaces Darwin necessárias para cada componente suportado.

## 2. Arquitetura

### zold-arm-ikernel

Módulos planejados (alguns apenas protótipo/stub hoje — ver `STATUS.md`):

- `loader`: análise e carregamento de Mach-O.
- `darwin`: interfaces de compatibilidade Darwin.
- `bsd`: interfaces POSIX/BSD.
- `mach`: modelo de portas e comunicação IPC.
- `runtime`: gerenciamento do ambiente convidado.
- `memory`: gerenciamento eficiente de memória.
- `process`: gerenciamento de processos convidados.
- `graphics`: abstração gráfica.
- `android`: integração com o sistema hospedeiro.

### zold-ios-arm

Aplicativo Android responsável por:

- Inicializar e encerrar o runtime.
- Configurar memória e recursos.
- Gerenciar arquivos do ambiente.
- Mostrar logs de inicialização.
- Exibir estado da GPU.
- Gerenciar aplicativos compatíveis.
- Apresentar interface de controle.

## 3. Linguagens

- Rust como linguagem principal.
- C/C++ somente quando necessário para interoperabilidade.
- Kotlin para o aplicativo Android.

## 4. Execução ARM64

Priorizar execução nativa de instruções ARM64.

Não implementar emulador de CPU como caminho padrão.

Verificar compatibilidade ABI, carregamento Mach-O, bibliotecas e interfaces de sistema.

## 5. Otimização

Prioridade para dispositivos com 4 GB de RAM:

- Carregamento sob demanda.
- Compartilhamento de páginas quando seguro.
- Evitar cópias desnecessárias.
- Reduzir processos auxiliares.
- Cache de bibliotecas.
- Gerenciamento de memória adaptativo.
- Limites de recursos configuráveis.

## 6. Aceleração gráfica

Backend gráfico selecionável (abstração; sem tradução de APIs Apple no estado atual):

1. Vulkan quando disponível.
2. OpenGL ES como alternativa.
3. Renderização por CPU como fallback.

Criar uma camada de abstração para futuras implementações de compatibilidade com APIs gráficas do iOS, incluindo as interfaces necessárias para aplicativos que dependem de Metal.

**Não afirmar compatibilidade Metal sem implementação real.**

## 7. Segurança

- Não exigir root.
- Utilizar APIs públicas do Android.
- Isolar processos convidados.
- Não desativar SELinux.
- Não solicitar privilégios elevados automaticamente.
- Não executar código desconhecido sem autorização.

## 8. Roadmap (realista)

Marcação honesta: `[x]` = protótipo/estrutura existe; não significa "iOS funciona".

- [x] 1. Inspecionar repositório e documentar a arquitetura.
- [x] 2. Criar estrutura dos dois projetos.
- [x] 3. Protótipo de estrutura do runtime ARM64 (sem executar guest).
- [x] 4. Parser Mach-O com validação/bounds checking (não carrega/reloca).
- [x] 5. Testes unitários básicos (parser/dispatcher/graphics/monitor).
- [x] 6. Stubs de interfaces Darwin (maioria retorna `-ENOSYS`).
- [x] 7. Seleção de backend gráfico (sem renderização/Metal).
- [x] 8. App Android de controle (UI; sem JNI/binário integrado).
- [x] 9. Métricas em processo (RAM/CPU/GPU counters básicos).
- [ ] 10. Testar no Moto G35 5G (requer APK + integração real do runtime).

Próximos marcos reais (necessários para algo executável):

- [ ] Carregar segmentos Mach-O em memória (mapeamento + permissões).
- [ ] Interceptar `svc #0x80` e despachar para o runtime (seccomp/trampolim).
- [ ] Implementar `write`/`exit` reais para um binário de teste mínimo.
- [ ] Empacotar/invocar o ikernel a partir do app Android (JNI/exec).
- [ ] Preparação de userland (fwprep/dyld shared cache) — trabalho grande.

## 9. Regras obrigatórias

- Não inventar APIs.
- Não fingir que componentes estão funcionando.
- Não criar implementações vazias apresentadas como completas.
- Compilar e testar cada etapa.
- Documentar limitações.
- Preservar funcionalidades já existentes.
- Não modificar o sistema Android hospedeiro.
- Consultar documentação e código-fonte do iDroid quando disponíveis, respeitando suas licenças.

## 10. Userland iOS

O ZOLD ARM pretende executar o **userland iOS** (não modificado) sobre Android ARM64. O userland **não é incluído** no repositório e deve ser obtido legalmente pelo usuário (extraído do próprio dispositivo iOS ou de firmware oficial da Apple).

### Target de fases (decisão do projeto)

- **Marco 1 — iOS 16 real:** executar userland iOS 16 real + um app/processo concreto (não apenas guests sintéticos), em ARM64 **nativo** em dispositivo Android (host Android/Linux). O qemu-aarch64 atual é apenas harness de teste/CI; o alvo é execução nativa no dispositivo/processador futuro. O primeiro alvo é um CLI simples (`true`/`ls`) usando um bundle pronto de userland iOS 16 (dyld shared cache + libs); não app GUI nem launchd/SpringBoard ainda.
- **Sem firmware único:** o runtime não deve depender de um IPSW/versão/kernel específico. O userland é tratado como pacote versionado (dyld shared cache, libsystem, etc.) e o núcleo deve ser agnóstico de firmware, com adaptadores por versão. Um pipeline de preparação (tipo fwprep) ainda não está implementado.
- **iOS 26/27:** depois de iOS 16 estabilizar. Prever versão/plugins desde agora, sem construir tudo adiante.
- **Estado real:** hoje o repositório valida guests sintéticos (builtin test/hello/illegal/carry, MEMOK, BSDOK) em qemu; existe um mini-dyld experimental parcial para bundle/dylibs, mas não resolve símbolos indiretos e não executa userland real. Userland real (dyld/shared cache completo, libsystem, processos/threads, Mach) é o próximo grande marco e ainda não está implementado.

### Componentes do userland iOS necessários (objetivo)

- **launchd** — init do iOS (PID 1)
- **SpringBoard** — shell e launcher do iOS
- **dyld** — linker dinâmico
- **Shared Cache** — cache de bibliotecas do sistema (CoreFoundation, UIKit, libdispatch, etc.)
- **Frameworks Apple** — UIKit, Foundation, CoreGraphics, CoreAnimation, Metal, IOKit, etc.
- **Aplicativos IPA** — apps do usuário (apenas builds não criptografados)

Para o marco 1, o mínimo realista é: dyld + shared cache + libsystem + um processo/app simples (começar por CLI) e as syscalls/Mach/threads necessárias. launchd/SpringBoard, frameworks gráficos e o resto do iOS completo são o alvo maior, não necessariamente o primeiro marco.

### Preparação do userland (pipeline fwprep, planejado)

Para preparar o userland iOS, será necessário implementar um pipeline similar ao `tools/fwprep` do iDroid. Ele deve gerar um **pacote de userland versionado** (não um firmware único), priorizando iOS 16; iOS 26/27 entram depois. O marco 1 precisa de dyld/shared cache + libsystem + um app/processo, não necessariamente launchd/SpringBoard completo:

1. **Baixar IPSW** da Apple (firmware oficial do iPhone)
2. **Extrair** imagens AEA/APFS do IPSW
3. **Preparar dyld shared cache** — rebase em slide 0, reescrever acessos a thread-pointer
4. **Gerar registro IOKit** a partir da device tree
5. **Criar Data volume** — personas, estado do Setup Assistant, disco APFS esparsos
6. **Registrar jobs launchd**

### Aviso legal

O ZOLD ARM **não inclui** código, binários, bibliotecas ou firmware da Apple (XNU, dyld, libdispatch, CoreFoundation, etc.). O userland iOS é de propriedade da Apple e deve ser obtido legalmente pelo usuário, respeitando os termos de licença da Apple.

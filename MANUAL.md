# ZOLD ARM — iOS on Android Compatibility Runtime

Você é um engenheiro de sistemas especializado em Rust, Linux, Android, ARM64, Darwin e compatibilidade binária.

Desenvolva o projeto **ZOLD ARM**, composto por:

- `zold-arm-ikernel`: runtime e camada de compatibilidade.
- `zold-ios-arm`: aplicativo Android para gerenciar e iniciar o ambiente iOS.

## 1. Objetivo

Criar um ambiente capaz de executar componentes compatíveis do userland iOS sobre Android/Linux ARM64, sem exigir root e sem emulação completa de CPU.

O Android permanece como sistema hospedeiro.

Não confundir execução nativa ARM64 com compatibilidade de APIs: implementar as interfaces Darwin necessárias para cada componente suportado.

## 2. Arquitetura

### zold-arm-ikernel

Implementar módulos independentes:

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

Implementar backend gráfico selecionável:

1. Vulkan quando disponível.
2. OpenGL ES como alternativa.
3. Renderização por CPU como fallback.

Criar uma camada de abstração para futuras implementações de compatibilidade com APIs gráficas do iOS, incluindo as interfaces necessárias para aplicativos que dependem de Metal.

Não afirmar compatibilidade Metal sem implementação real.

## 7. Segurança

- Não exigir root.
- Utilizar APIs públicas do Android.
- Isolar processos convidados.
- Não desativar SELinux.
- Não solicitar privilégios elevados automaticamente.
- Não executar código desconhecido sem autorização.

## 8. Desenvolvimento incremental

Trabalhar por etapas:

1. Inspecionar o repositório e documentar a arquitetura.
2. Criar estrutura dos dois projetos.
3. Implementar protótipo ARM64 do runtime.
4. Implementar parser Mach-O seguro.
5. Criar testes de compatibilidade.
6. Implementar interfaces Darwin progressivamente.
7. Criar backend gráfico.
8. Desenvolver aplicativo Android.
9. Medir consumo de RAM, CPU e GPU.
10. Testar no Moto G35 5G.

## 9. Regras obrigatórias

- Não inventar APIs.
- Não fingir que componentes estão funcionando.
- Não criar implementações vazias apresentadas como completas.
- Compilar e testar cada etapa.
- Documentar limitações.
- Preservar funcionalidades já existentes.
- Não modificar o sistema Android hospedeiro.
- Consultar documentação e código-fonte do iDroid quando disponíveis, respeitando suas licenças.

## 10. Primeira tarefa

Antes de implementar:

1. Inspecione o ambiente e os repositórios disponíveis.
2. Identifique a arquitetura existente do iDroid.
3. Identifique quais componentes podem ser reaproveitados legalmente.
4. Proponha a arquitetura do ZOLD ARM.
5. Crie um roadmap técnico realista.
6. Implemente somente a primeira etapa após validar as dependências.

**Resultado esperado:** um runtime experimental, modular e otimizado de compatibilidade iOS sobre Android ARM64, com aceleração gráfica quando disponível.

## 11. Userland iOS

O ZOLD ARM executa o **userland iOS** (não modificado) sobre Android ARM64. O userland não é incluído no repositório — deve ser obtido legalmente pelo usuário (extraído do próprio dispositivo iOS ou de firmware oficial da Apple).

### Componentes do userland iOS necessários

- **launchd** — init do iOS (PID 1)
- **SpringBoard** — shell e launcher do iOS
- **dyld** — linkedor dinâmico
- **Shared Cache** — cache de bibliotecas do sistema (CoreFoundation, UIKit, libdispatch, etc.)
- **Frameworks Apple** — UIKit, Foundation, CoreGraphics, CoreAnimation, Metal, IOKit, etc.
- **Aplicativos IPA** — apps do usuário (apenas builds não criptografados)

### Preparação do userland (pipeline fwprep)

Para preparar o userland iOS, será necessário implementar um pipeline similar ao `tools/fwprep` do iDroid:

1. **Baixar IPSW** da Apple (firmware oficial do iPhone)
2. **Extrair** imagens AEA/APFS do IPSW
3. **Preparar dyld shared cache** — rebase em slide 0, reescrever acessos a thread-pointer
4. **Gerar registro IOKit** a partir da device tree
5. **Criar Data volume** — personas, estado do Setup Assistant, disco APFS esparsos
6. **Registrar jobs launchd**

### Aviso legal

O ZOLD ARM **não inclui** código, binários, bibliotecas ou firmware da Apple (XNU, dyld, libdispatch, CoreFoundation, etc.). O userland iOS é de propriedade da Apple e deve ser obtido legalmente pelo usuário, respeitando os termos de licença da Apple.

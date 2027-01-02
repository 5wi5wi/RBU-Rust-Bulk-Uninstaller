<div align="center">
  <img src="../../assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Desinstale software do Windows em massa, limpe os resíduos e mantenha seu PC limpo.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>Uma reescrita nativa e rápida em Rust do Bulk Crap Uninstaller para Windows 10 e 11 (x64 &amp; Arm64).</p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/github/v/release/5wi5wi/RBU-Rust-Bulk-Uninstaller?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;label=Latest%20Release" alt="Latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases"><img src="https://img.shields.io/github/downloads/5wi5wi/RBU-Rust-Bulk-Uninstaller/total?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;label=Downloads" alt="Total downloads"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/5wi5wi/RBU-Rust-Bulk-Uninstaller/ci.yml?branch=main&amp;style=for-the-badge&amp;logo=githubactions&amp;logoColor=white&amp;label=CI" alt="CI build status"></a>
    <a href="#installation"><img src="https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20ARM64-0078D4?style=for-the-badge&amp;logo=windows11&amp;logoColor=white" alt="Platform: Windows x64 and ARM64"></a>
    <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-3da639?style=for-the-badge&amp;logo=opensourceinitiative&amp;logoColor=white" alt="License: MIT or Apache-2.0"></a>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Built_with-Rust-000000?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Built with Rust"></a>
    <a href="https://rustyard.store/apps/rbu/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" height="28"></a>
  </p>
  <p>
    <a href="../../README.md">English</a> ·
    <a href="README.uk.md">Українська</a> ·
    <a href="README.zh-CN.md">简体中文</a> ·
    <a href="README.tr.md">Türkçe</a> ·
    <a href="README.hi.md">हिन्दी</a> ·
    <a href="README.es.md">Español</a> ·
    <a href="README.ar.md">العربية</a> ·
    <a href="README.fr.md">Français</a> ·
    <strong>Português</strong> ·
    <a href="README.id.md">Bahasa Indonesia</a> ·
    <a href="README.ru.md">Русский</a>
  </p>
  <!-- Pending listings: uncomment each line once the package is live.
    <img src="https://img.shields.io/badge/Scoop-RBU-2f81f7?style=for-the-badge" alt="Scoop">
    <img src="https://img.shields.io/badge/WinGet-RBU-0078D4?style=for-the-badge" alt="WinGet">
  -->
</div>

---

O RBU é uma reescrita independente e clean-room em Rust do [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller). Ele é distribuído como binários nativos autocontidos (sem runtime .NET, sem WebView2, sem serviço em segundo plano e sem telemetria), com um aplicativo de desktop `egui` com estilo Fluent e uma CLI programável que compartilham um único mecanismo.

> [!NOTE]
> O RBU foi inspirado no BCU, mas não é afiliado nem endossado pela Klocman ou pelo projeto BCU.

## Capturas de tela

| Escuro | Claro |
| --- | --- |
| ![Tema escuro do RBU](../../assets/screenshot-dark.png) | ![Tema claro do RBU](../../assets/screenshot-light.png) |

<details>
<summary>Mais telas (Gerenciador de inicialização, Resíduos, Configurações)</summary>

| Gerenciador de inicialização | Resíduos do assistente | Configurações |
| --- | --- | --- |
| ![Gerenciador de inicialização](../../assets/screenshot-startup-dark.png) | ![Resíduos do assistente](../../assets/screenshot-leftovers-dark.png) | ![Configurações](../../assets/screenshot-settings-dark.png) |

</details>

### Comparação entre RBU e BCU

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## Destaques

- **GUI em 11 idiomas:** Troca dinâmica ao vivo sem dependências para English, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia e Русский, com fontes de fallback por alfabeto e suporte a RTL para o árabe.
- **Descoberta paralela em 14 fontes:** Registro (HKLM/HKCU de 32 e 64 bits), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, aplicativos órfãos e pastas portáteis personalizadas — além de Recursos e Atualizações do Windows opcionais.
- **Interface Fluent moderna:** Layout em quatro zonas, Gerenciador de inicialização, tabela virtualizada agrupada, mapa de árvore da pegada em disco, Inspetor deslizante, pesquisa classificada por relevância e temas Escuro/Claro/Sistema sem cintilação.
- **Desinstalação em massa e forçada inteligente:** Ordenação que prioriza interativas, execuções paralelas opcionais para não-MSI, verificações de saída cientes do Chromium, hooks pré/pós, **Tentar novamente** / **Encerrar travado** e **Desinstalação forçada** para desinstaladores quebrados.
- **Limpeza segura de Resíduos e Quarentena:** Limpeza de arquivos e Registro pontuada por confiança, com barreiras de revisão, quarentena verificada por SHA-256, fallback para a Lixeira e backups `.reg` autenticados.
- **Triagem rápida e ferramentas avançadas:** Verificações de assinatura, cache de uso de disco, seleção entre pesquisas, tags, correspondência de **Janela de destino**, predefinições `.rbul`/`.bcul`, menu de contexto do Explorador, histórico de desinstalação e atualizações verificadas.

## Segurança em primeiro lugar

Leia as [orientações de relato privado](../../SECURITY.md) antes de compartilhar detalhes sensíveis. Para correções comuns, consulte o [guia de contribuição](../../CONTRIBUTING.md).

- **Inicia sem elevação** por padrão — eleve apenas ao remover aplicativos para todos os usuários, chaves HKLM ou ao usar **Criar ponto de restauração**. A opção **Configurações → Geral → Sempre inicie como administrador** solicita UAC quando a GUI abre; cancelar continua sem elevação.
- **Quarentena:** Restaure com a mesma conta e o mesmo nível de elevação. Sessões comuns usam `%LOCALAPPDATA%\rbu\quarantine` para dados de usuário. Sessões elevadas usam `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`. Lotes de usuário antigos não podem ser restaurados com elevação. A limpeza entre volumes exige uma transferência confirmada para a Lixeira. Os dados de recuperação da máquina em `%ProgramData%\RBU-Recovery-v1\<SID>` nunca são removidos por `/PURGEDATA` nem por `rbu self-clean --all`; exclua explicitamente um lote de máquina selecionado com `rbu quarantine purge BATCH_ID --machine --yes` em uma sessão elevada.
- **Backups do Registro:** Restaure HKCU sem elevação. Para HKLM, visualize o lote como administrador e confirme com `rbu quarantine restore BATCH_ID --machine --yes`. A restauração preserva a visualização do Registro e ignora valores idênticos. Valores em conflito revertem o arquivo afetado.
- **Barreiras rígidas:** Lista de bloqueio de caminhos do sistema, proteção de resíduos compartilhados, guardas contra nomes genéricos e bloqueios estritos de Desinstalação forçada para entradas Protegidas, Componentes do sistema, Store/AppX, iniciadores de jogos, MSI e raízes do sistema.
- **Segurança de memória:** `rbu-core`, `rbu-cli` e `rbu-gui` impõem `#![forbid(unsafe_code)]`; toda a FFI Win32/WinRT fica isolada em `rbu-win32`.
<a id="installation"></a>

## Instalação

Baixe a versão mais recente em [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest):

| Plataforma | Instalador | ZIP portátil |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **Instalador:** Oferece suporte a instalações por usuário (sem administrador) ou para todos os usuários, atalhos opcionais e adição de `rbu` ao `PATH`.
- **Portátil:** Extraia e execute `rbu-gui.exe` ou `rbu.exe`.
- **Atualizações:** A instalação automática verifica o SHA-256 e tenta obter a atestação de build do GitHub para o fluxo de trabalho e a tag exatos da versão, usando o GitHub CLI no diretório padrão Program Files. Sem `RBU_REQUIRE_ATTESTATION=1`, uma CLI ausente ou não autenticada ignora a atestação com um aviso. Uma verificação de atestação que falhe, ou uma CLI ausente ou não autenticada quando `RBU_REQUIRE_ATTESTATION=1`, recusa a atualização.

> [!WARNING]
> A assinatura Authenticode é opcional. O Windows SmartScreen pode avisar sobre builds não assinadas. Uma soma de verificação detecta alterações no arquivo. Verifique a proveniência com a atestação abaixo.

<details>
<summary>Lista de verificação de versão &amp; assinatura do mantenedor</summary>

**Mantenedores.** Aguarde a execução de CI da branch principal, incluindo os testes de versão, passar no commit candidato exato antes de criar uma nova tag de versão. Proteja as tags de versão contra edição e exclusão nas regras do repositório. Uma versão com falha precisa de uma nova tag se o commit mudar. Para assinar versões, configure `RBU_SIGNING_PFX` (PFX em base64) e `RBU_SIGNING_PASSWORD` como segredos do Actions. Defina a variável de repositório `RBU_REQUIRE_SIGNATURE=true` para bloquear versões não assinadas. A assinatura é executada apenas para tags. O publicador verifica a tag novamente e compara o digest de cada asset de rascunho antes da publicação.

</details>

### Verificar a proveniência da versão

Compare o SHA-256 do download com a entrada para esse nome de arquivo exato em `SHA256SUMS.txt`. Uma correspondência verifica a cópia local. Para verificar a origem da build, valide a atestação em relação ao repositório, ao fluxo de trabalho e à tag de versão esperados. Substitua a versão e o nome do arquivo baixados.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

Se a verificação falhar, pare antes da instalação. O atualizador automático só aceita o canal de versões deste projeto. As verificações Authenticode nos desinstaladores instalados são separadas da proveniência da versão.

### Desinstalação e limpeza

- **Instalação do Inno Setup:** Desinstale o RBU nas Configurações do Windows ou execute o desinstalador com `/VERYSILENT /PURGEDATA` para uma desinstalação silenciosa que também remove configurações salvas, histórico, logs, arquivos em quarentena e backups `.reg`. Isso se aplica somente ao perfil do usuário atual; os dados de recuperação da máquina em `%ProgramData%\RBU-Recovery-v1` não são removidos — exclua os lotes selecionados com `rbu quarantine purge BATCH_ID --machine --yes` de uma sessão elevada.
- Quando outra instalação do RBU está registrada ou é proprietária de um comando do Explorador ou marcador no PATH, a limpeza preserva os dados compartilhados do usuário. Somente o atualizador recupera sessões de atualização abandonadas.
- **Portátil / Scoop:** `rbu self-clean --dry-run` pré-visualiza as remoções. Execute `rbu self-clean --cache-only --yes` para limpar os caches de execução do RBU (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) e os arquivos `.tmp` de gravação atômica (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`), ou `rbu self-clean --all --yes` para remover também todos os dados de usuário salvos do RBU. `rbu self-clean --all` remove apenas os dados do RBU do usuário atual; os lotes de recuperação da máquina em `%ProgramData%\RBU-Recovery-v1` não são removidos — exclua os lotes selecionados explicitamente com `rbu quarantine purge BATCH_ID --machine --yes` em uma sessão elevada.

## Início rápido

### GUI

Execute `rbu-gui.exe`. Use a barra lateral para pesquisar, filtrar, agrupar ou marcar aplicativos com tags, selecione tudo o que deseja remover em diferentes pesquisas e clique em **Desinstalar** (ou **Desinstalar silenciosamente** / **Desinstalação forçada**).

Abra um arquivo, pasta ou atalho diretamente com `rbu-gui.exe --target-path <path>`, ou arraste-o para `rbu-gui.exe`. Ative o menu por usuário **Desinstalar com RBU no Explorador** em **Configurações → Integração do explorador**.

| Atalho | Ação |
| --- | --- |
| `Ctrl+F` | Focar a pesquisa |
| `F5` | Verificar novamente os aplicativos |
| `Ctrl+A` | Selecionar todos os aplicativos visíveis |
| `Up` / `Down` / `Space` | Navegar pelas linhas / alternar a caixa de seleção (ou capturar a **Janela de destino** armada) |
| `Delete` | Abrir o assistente de desinstalação para a seleção |
| `Esc` | Cancelar a **Janela de destino** ou fechar o modal ativo |

### CLI

Listas `.bcul` simples aceitam no máximo 4,096 entradas. Importações com tamanho excedido falham por completo. Forneça um ID instalado exato quando um nome for ambíguo. A GUI exclui aplicativos protegidos das seleções de predefinições.

Execute `rbu --help` ou `rbu <command> --help` para ver todas as opções.

```powershell
# List and filter installed apps
rbu list --source winget --filter git

# Filter by drive; optionally include lazy-loaded Windows components and updates
rbu list --drive D:\ --json
rbu list --include-features --include-updates

# Preview an uninstall without making changes
rbu uninstall "winget:Git.Git" --dry-run

# Quiet uninstall with restore point and leftover cleanup
rbu uninstall "winget:Git.Git" --yes --quiet --restore-point --remove-junk good
# Review the dry run before including settings and personal files.
rbu uninstall "winget:Git.Git" --dry-run --remove-junk good --include-app-data

# Register locked leftovers for deletion at next reboot (elevated, requires --remove-junk)
rbu uninstall "winget:Git.Git" --yes --quiet --remove-junk good --delete-on-reboot

# Run a reusable .rbul preset (preview first)
rbu uninstall --preset .\cleanup.rbul --dry-run --json

# Import a read-only .bcul list; --dry-run shows detected Installer Quirks
rbu uninstall --preset .\other-pc.bcul --dry-run

# Maintenance utilities
rbu scan-junk "winget:Git.Git"
rbu dead-registry --dry-run
rbu program-files --remove --dry-run
rbu startup list
rbu quarantine list
rbu quarantine restore <BATCH_ID> --dry-run
rbu quarantine purge <BATCH_ID> --machine --dry-run
rbu self-clean --dry-run
rbu export apps.json
rbu restore-point create --description "before cleanup"
rbu update --check
```

Para atualizações portáteis, o JSON informa `handed_off: true` quando o auxiliar é iniciado. A CLI mantém `applied` como falso até que a instalação possa ser confirmada. Em um `rbu update --check --json` subsequente, `last_portable_result` mostra o último resultado registrado para essa instalação, se disponível.

**Códigos de saída:** `0` sucesso · `1` falha/interrompido · `2` erro de uso · `3` sucesso parcial · `4` reinicialização necessária.

<details>
<summary>Contrato técnico da CLI (verificações de assinatura, comandos do Windows, migração de scripts)</summary>

**Verificações de assinatura.** As verificações em segundo plano da GUI e `--verify-signatures` usam verificação Authenticode offline, incluindo catálogos do Windows. O status JSON `valid` exclui verificações de revogação; o valor legado `valid_offline` é lido como `valid`. Adicione `--verify-revocation` para solicitar verificações de revogação da cadeia do Windows, que podem contatar autoridades de certificação. Verificações bem-sucedidas informam `valid_with_revocation`. `unsigned` significa que nenhuma assinatura foi encontrada, enquanto `unchecked` significa que nenhum veredito foi obtido. Verifique novamente se um executável inspecionado mudar antes da inicialização.

**Comandos do Windows.** O RBU executa desinstaladores EXE nativos. Nomes simples são resolvidos apenas para um EXE em System32 ou PATH. WinGet e Chocolatey exigem seus executáveis nativos. Instalações do Scoop que têm apenas um shim CMD ou PowerShell são ignoradas. Arquivos BAT, CMD, PS1 e MSI não podem ser iniciados diretamente. Remoções de MSI usam msiexec.exe. Para um hook personalizado confiável, nomeie explicitamente um EXE de interpretador e revise o comando antes de aprová-lo no assistente.

**Migração de scripts.** Faça uma simulação com `--dry-run` e depois substitua por `--yes` para autorizar `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge` ou `self-clean`. Para restaurações de HKLM com elevação, use `rbu quarantine restore BATCH_ID --machine --yes`. A confirmação ausente sai com código 2 sem solicitar entrada. Mantenha o mesmo modo nas duas execuções. A CLI usa `--quiet` por padrão e ignora aplicativos sem um comando silencioso. Use `--interactive` para executar o desinstalador normal do fornecedor. Pipes e `--json` afetam apenas a saída. Itens ignorados retornam o código 3 mesmo durante a pré-visualização. Revise o `plan` e o relatório de limpeza antes de executar. Componentes do Windows exigem elevação, e a limpeza com exclusão na reinicialização também exige direitos de administrador. Requisitos específicos do fornecedor e bloqueios ativos ainda podem alterar o resultado.

</details>

<details>
<summary>Revisando resíduos &amp; restaurando backups de inicialização</summary>

Use o localizador de resíduos para pesquisar pelo nome do aplicativo depois que ele foi removido.
Desmarque uma caixa de seleção para manter um arquivo específico. O RBU ignora pastas que não consegue
listar por completo. Use **Abrir pasta** para inspecioná-las no Explorador. Na linha de comando,
`--remove-junk` mantém os dados do aplicativo a menos que você adicione `--include-app-data`.
O limite de confiança e as verificações de caminhos compartilhados continuam valendo.

Resíduos de documentos pessoais e arquivos de salvamento são sinalizados para revisão, desmarcados por padrão e ignorados, a menos que sejam selecionados explicitamente. A tabela `scan-junk` da CLI os marca na coluna `REVIEW` e explica o motivo em `REASON`.

Antes de remover uma entrada de inicialização, o RBU salva uma cópia em um lote de quarentena
em `%LOCALAPPDATA%\rbu\quarantine` (ou `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`
para entradas de toda a máquina em uma sessão elevada). A remoção é interrompida se a cópia
falhar. Mantenha esses lotes privados: eles podem conter argumentos de comando e definições de tarefas.

- Restaure um backup de inicialização pelo **Histórico** na GUI, ou pela CLI encontrando o ID
  do lote com `rbu quarantine list` e executando `rbu quarantine restore <BATCH_ID> --yes`
  (faça uma pré-visualização antes com `--dry-run`).
- Para entradas de inicialização de toda a máquina capturadas em uma sessão elevada, execute
  `rbu quarantine restore <BATCH_ID> --machine --yes` como administrador
  (faça uma pré-visualização antes com `--dry-run`).
- A restauração recria os valores Run/RunOnce em sua exibição original do Registro,
  tarefas agendadas ou arquivos/atalhos da pasta Inicializar sem sobrescrever entradas existentes.

</details>

## Compilação a partir do código-fonte

Requer Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK e PowerShell. Builds do instalador baixam uma cópia portátil do Inno Setup 6.7.1 e verificam o SHA-256 fixado antes da extração.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

Use o mesmo alvo para compilação e empacotamento. Para ARM64, substitua `x86_64` por `aarch64` tanto no triple do alvo quanto no diretório de origem. Para gerar pacotes de versão em `dist\`:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

<details>
<summary>Medições de quadro</summary>

Execute as duas sondagens de 5,000 entradas de forma independente no perfil de teste do Windows. Cada uma registra a mediana de 12 quadros egui headless após o aquecimento. Meça separadamente o conjunto de trabalho de pico de cada executável de teste. Os resultados incluem layout e preparação de formas, excluindo a apresentação da GPU.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

O log em tempo real exibe as últimas 1,024 mensagens. A opção Copiar registro exporta toda a execução.

</details>

---
<a id="license"></a>

## Licença

Licenciado sob dupla licença [MIT](../../LICENSE-MIT) ou [Apache-2.0](../../LICENSE-APACHE), à sua escolha.

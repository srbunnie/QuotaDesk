# Roteiro

**Português** · [English](ROADMAP.en.md)

Com a versão **0.5.0**, o QuotaDesk concluiu a migração da base em `.NET 10.0 WinForms` para **Tauri 2 + Rust** (`apps/desktop`), preservando o escritório voxel, os cards, a privacidade local e os conectores sem depender de código acoplado ao Windows. A edição anterior em `.NET 10.0` foi preservada na branch [`legacy/winforms-net10`](https://github.com/srbunnie/QuotaDesk/tree/legacy/winforms-net10) e não recebe mais novos recursos.

O foco agora é consolidar o uso diário no Windows e levar os mesmos pacotes nativos para **Linux** (Ubuntu Desktop primeiro) e **macOS** (experimental, sem assinatura paga).

## Estado da plataforma

| Peça | Windows (v0.5.1 publicado) | Linux (planejado) | macOS (planejado) |
|---|---|---|---|
| App desktop | Tauri 2 + WebView2 (`apps/desktop`) | Tauri 2 + WebKitGTK | Tauri 2 + WKWebView |
| Ícone de status | Tray nativo dinâmico | StatusNotifierItem (tray) | Ícone na barra de menus |
| Barra na borda da tela | Instantânea (On/Off) por borda/monitor | X11 / Wayland (`layer-shell` / overlay) | Barra flutuante por monitor |
| Credenciais e banco | SQLite + DPAPI local | SQLite + Secret Service (`libsecret`) | SQLite + Keychain |
| Pasta de dados | `%LOCALAPPDATA%\com.quotadesk.opensource.dev` | `~/.local/share/com.quotadesk.opensource.dev` | `~/Library/Application Support/com.quotadesk.opensource.dev` |
| Notificações | Notificação nativa do Windows (`WinRT`) | `libnotify` / `notify-rust` | Central de Notificações |
| statusLine do Claude Code | `claude-statusline.ps1` | Script `sh` | Script `sh` |
| Instalação | `.exe` (NSIS), `.msi`, `.zip` portátil e `install.ps1` | `.deb` (principal) e `.AppImage` | `.dmg` com assinatura ad-hoc (experimental) e compilação a partir do código |

## Próximas etapas

### 1. Idioma e refinamento da interface Tauri
- **Interface em inglês e português no painel:** devolver o seletor de idioma completo (`PT / EN`) diretamente na UI em `apps/desktop/ui`.
- **Acessibilidade e densidade dos cards:** ajustes finos de largura e quebra de selos (`↻ N resets`, selo de pendências) em larguras compactas.

### 2. Pacotes Linux e macOS

A ordem é: **Windows estável → Linux (Ubuntu Desktop) → macOS experimental.** Cada fase só começa quando a anterior tem CI verde e um roteiro de teste manual executado.

**Fase 0 — Windows estável (em andamento)**
- Corrigir os achados da revisão de segurança e estabilidade (hosts permitidos em Kimi/Cursor, `RefreshGate` em todos os leitores, ciclo de vida em segundo plano, provedores novos ligados à UI).
- CI de pull request (`ci.yml`) e `release.yml` que gera a release **somente como rascunho**: a publicação continua manual.

**Fase 1 — Linux, Ubuntu Desktop (22.04, 24.04 e mais novos)**
- **Pacotes:** `.deb` como formato principal e `.AppImage` como alternativa (exige `libfuse2`; documentar). Build no runner `ubuntu-22.04` para manter a compatibilidade com glibc.
- **Por que não Flatpak nem Snap agora:** o app lê credenciais de outras ferramentas em `~/.codex`, `~/.claude` e `~/.kimi`, e o isolamento desses formatos exige permissão ampla à home (ou confinamento clássico no Snap). Reavaliar depois.
- **Código:** `libsecret` via `secret-tool` (já esboçado em `credential_store.rs`), leitor do Antigravity sem `powershell.exe`, `statusLine` em `sh`, dependência de `libayatana-appindicator3-1` no `.deb`.
- **Wayland:** é a sessão padrão do Ubuntu e não deixa o app posicionar a própria janela nem mantê-la sempre no topo; a barra na borda e a posição do painel junto à bandeja precisam de teste real.
- **Tela Turing:** grupo `dialout` e regra `udev` (o `brltty` do Ubuntu costuma capturar adaptadores CH340).
- **Desenvolvimento no Windows:** `apps/desktop/scripts/linux-dev.ps1` usa o Docker Desktop (Linux real via WSL2) para compilar, testar, gerar o `.deb`/`.AppImage` e conferir o `apt install` em Ubuntu 22.04 e 24.04 limpos. Não cobre área de trabalho: bandeja, Wayland e barra na borda pedem uma VM Ubuntu Desktop.
- **Futuro:** repositório apt próprio, assinado, para atualizar pelo Atualizador de Software do Ubuntu.

**Fase 2 — macOS, experimental e sem assinatura paga**
- Sem o Apple Developer Program não há notarização: o Gatekeeper bloqueia o `.dmg` baixado pelo navegador. O app só roda no Apple Silicon com assinatura ad-hoc (`"signingIdentity": "-"`), que é gratuita.
- **Canais:** (1) compilar a partir do código, com script e fórmula Homebrew num tap próprio (o que se compila na máquina não recebe quarentena); (2) `.dmg` ad-hoc gerado no CI, com SHA-256, attestation e instruções de "Abrir mesmo assim". O cask do repositório oficial do Homebrew não deve ser tentado (confirmar a regra atual de Gatekeeper antes).
- **Código:** Keychain via API nativa (`security-framework`) em vez do `security -w` (o segredo aparece na linha de comando), barra de menus e barra na borda.
- **Testes:** no Mac Mini, incluindo baixar o `.dmg` pelo navegador de uma pré-release para ver a experiência real do Gatekeeper. Publicar só arm64 no início; Intel só se houver demanda e testador.
- **Futuro:** reavaliar o Apple Developer Program se houver demanda real.

**CI multiplataforma**
- `cargo test` e `npm run test:ui` em Windows, Linux e macOS a cada PR. Como não haverá os três sistemas à mão, é o CI que pega um `cfg(windows)` esquecido antes do merge.
- Só Windows e Linux entram na release estável; o macOS sai como pré-lançamento (`prerelease`).

**Atualizações**
- **Aviso de nova versão (variante simples):** o app consulta `releases/latest` no GitHub (no backend Rust, com CSP fechada), compara versões com SemVer, ignora rascunhos e pré-lançamentos, guarda o resultado em cache por 1 hora e pode ser desligado em Configurações. Mostra um ícone no cabeçalho e abre a página da release. Não baixa nem executa instaladores.
- **Atualização automática:** só com `tauri-plugin-updater` e assinatura Ed25519 (chave fora do repositório). Vale para NSIS, AppImage e o `.app` do macOS. Instalações por `.deb` ou gerenciador de pacotes só mostram o aviso.
- **Política de releases:** PR aprovado e com CI verde → merge na `main` → tag `vX.Y.Z` criada só sobre commit da `main` → `release.yml` gera o rascunho → publicação manual.

### 3. Leitores e conexões
- **Configuração guiada do Claude Code no app:** aplicar e validar `statusLine` e `hooks` em `%USERPROFILE%\.claude\settings.json` com backup automático e um clique, evitando caminhos antigos após atualizações.
- **Cursor, Kimi Code e OpenCode Go:** concluir a cobertura de telemetria de uso em tempo real e testes ponta a ponta nos três leitores.
- **OpenRouter e Magnific:** avisar proativamente antes de vencer a autorização OAuth de 7 dias e suportar troca rápida de workspace/chave pessoal direto pelo card.
- **Anthropic API:** resumo visual de custo acumulado (30 dias) e projeção de consumo mensal junto aos cards de assinatura.

### 4. Telinha USB (Turing 3,5") e histórico
- **Mais dispositivos e rotações:** escolher sentido da rotação (90° horário/anti-horário) e economia de banda quando a sessão do sistema estiver bloqueada.
- **Permissões de porta serial fora do Windows:** documentar e validar regras `udev` (Linux) e dispositivos serial USB no macOS.
- **Painel de histórico local:** visualizar tendência semanal e comparações entre provedores usando apenas o banco `quotadesk.sqlite3` local.

## Como ajudar

- Abra uma [issue](https://github.com/srbunnie/QuotaDesk/issues) informando seu sistema operacional, ambiente de desktop ou modelo de tela USB para priorizarmos suporte e testes.
- Siga as regras de segurança e privacidade em [SECURITY.md](SECURITY.md) e o guia de desenvolvimento em [docs/docs/md/develop.md](docs/docs/md/develop.md).
- Para adicionar uma nova ferramenta de IA, use a skill [`skills/add-provider`](skills/add-provider/SKILL.md) e leia [AGENTS.md](AGENTS.md#tutorial-adicionar-uma-ferramenta).

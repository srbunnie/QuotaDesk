# Roteiro

**Português** · [English](ROADMAP.en.md)

Com a versão **0.5.0**, o QuotaDesk concluiu a migração da base em `.NET 10.0 WinForms` para **Tauri 2 + Rust** (`apps/desktop`), preservando o escritório voxel, os cards, a privacidade local e os conectores sem depender de código acoplado ao Windows. A edição anterior em `.NET 10.0` foi preservada na branch [`legacy/winforms-net10`](https://github.com/srbunnie/QuotaDesk/tree/legacy/winforms-net10) e não recebe mais novos recursos.

O foco agora é consolidar o uso diário no Windows e levar os mesmos pacotes nativos para **Linux** e **macOS**.

## Estado da plataforma

| Peça | Windows (v0.5.0 shipped) | Linux (planejado) | macOS (planejado) |
|---|---|---|---|
| App desktop | Tauri 2 + WebView2 (`apps/desktop`) | Tauri 2 + WebKitGTK | Tauri 2 + WKWebView |
| Ícone de status | Tray nativo dinâmico | StatusNotifierItem (tray) | Ícone na barra de menus |
| Barra na borda da tela | Instantânea (On/Off) por borda/monitor | X11 / Wayland (`layer-shell` / overlay) | Barra flutuante por monitor |
| Credenciais e banco | SQLite + DPAPI local | SQLite + Secret Service (`libsecret`) | SQLite + Keychain |
| Pasta de dados | `%LOCALAPPDATA%\com.quotadesk.opensource.dev` | `~/.local/share/com.quotadesk.opensource.dev` | `~/Library/Application Support/com.quotadesk.opensource.dev` |
| Notificações | Notificação nativa do Windows (`WinRT`) | `libnotify` / `notify-rust` | Central de Notificações |
| statusLine do Claude Code | `claude-statusline.ps1` | Script `sh` | Script `sh` |
| Instalação | `.exe` (NSIS), `.msi`, `.zip` portátil e `install.ps1` | `.AppImage` e `.deb` | `.dmg` assinado e notarizado |

## Próximas etapas

### 1. Idioma e refinamento da interface Tauri
- **Interface em inglês e português no painel:** devolver o seletor de idioma completo (`PT / EN`) diretamente na UI em `apps/desktop/ui`.
- **Acessibilidade e densidade dos cards:** ajustes finos de largura e quebra de selos (`↻ N resets`, selo de pendências) em larguras compactas.

### 2. Pacotes Linux e macOS
- **Linux:** validar build Tauri em GNOME/KDE (X11 e Wayland), empacotar `.AppImage` e `.deb`, adaptar armazenamento seguro (`libsecret`) e `statusLine` em `sh`.
- **macOS:** adaptar armazenamento seguro (Keychain), barra na borda e assinar/notarizar `.dmg` universal (Apple Silicon + Intel).
- **CI multiplataforma:** rodar `cargo test` e `npm run test:ui` em Windows, Linux e macOS a cada PR.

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

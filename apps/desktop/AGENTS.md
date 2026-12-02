# Agentes — QuotaDesk Tauri

Estas instruções valem para `apps/desktop` e complementam o `AGENTS.md` da raiz.

## Qual versão editar

- A migração Tauri nesta pasta é a implementação canônica para o trabalho de migração.
- `src/QuotaDesk` na raiz é a versão WinForms legada e serve como referência de comportamento até a paridade Windows ser concluída. Não porte novas mudanças da migração para WinForms nem remova o legado sem pedido explícito.
- A primeira plataforma de entrega é Windows. Mantenha código e decisões específicos do Windows atrás de `cfg(windows)` ou feature flags; Linux e macOS serão adaptados depois da validação Windows.
- O dashboard agregado de custo, tokens e limites está adiado. A tela Turing mostra somente os escritórios voxel já existentes.

## Mapa do código

- `src-tauri/src/`: comandos Tauri, adaptadores de providers, persistência SQLite, hooks locais, integração serial e lógica de domínio Rust.
- `ui/`: HTML, CSS e JavaScript da janela flutuante, configurações e Loft voxel.
- `src/` e `prepare-assets.mjs`: assets originais e preparação das cópias locais consumidas pela UI; não versione arquivos gerados em `ui/assets`.
- `scripts/test-windows.ps1`: testes Rust no Windows com a configuração necessária para o harness.
- `README.md`: capacidades e comandos desta migração; `MIGRATION_STATUS.md`: paridade verificada, lacunas e próximas etapas.

## Privacidade e dados locais

- Não adicione telemetria, analytics, sincronização ou coleta de dados do QuotaDesk. Chamadas diretas a providers só podem consultar os dados necessários à integração documentada; não envie prompts nem chame modelos.
- SQLite, preferências e credenciais ficam no perfil local do usuário. No Windows, a base fica em `%LOCALAPPDATA%\com.quotadesk.opensource.dev`; não use caminhos fixos alternativos nem leia a base WinForms.
- Credenciais Windows devem permanecer protegidas com DPAPI e nunca retornar à UI. Não registre tokens, payloads de sessão, prompts, caminhos completos ou respostas privadas em logs ou testes versionados.
- A integração de atividade Claude Code aceita conexões somente em loopback e retém estado resumido em memória. Preserve esses limites ao alterar os hooks.
- A tela Turing é opt-in e transmite apenas o Loft voxel, sem dashboard ou conteúdo de sessão.
- Nunca adicione chaves, tokens, bancos de dados, arquivos de conta ou `.env*` ao repositório. Rode `scripts/scan-leaks.ps1 -All` na raiz antes de encerrar uma fatia.

## Comandos de desenvolvimento e validação

Execute a partir de `apps/desktop`:

```powershell
npm run dev
powershell -ExecutionPolicy Bypass -File .\scripts\test-windows.ps1
npm run test:dock
npm run build:windows
```

`npm run build:windows` ativa as features de inicialização automática do usuário atual e notificações nativas e inclui o WebView2 offline nos bundles; o build pode consumir centenas de MiB temporários. Use um `CARGO_TARGET_DIR` em `%TEMP%` para builds de validação e nunca execute instaladores sobre uma instalação existente sem antes conferir o destino.

Para verificações rápidas, a partir da raiz:

```powershell
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
node --check apps/desktop/ui/loft.js
git diff --check
powershell -ExecutionPolicy Bypass -File scripts/scan-leaks.ps1 -All
```

Para compilar e testar no Linux a partir do Windows, use o Docker Desktop (Linux real via WSL2) com `scripts/linux-dev.ps1`: `image` (uma vez), `test`, `check`, `bundle` (gera `.deb` e `.AppImage` em `dist/linux-dev`), `verify-deb` e `shell`. O container não tem área de trabalho; bandeja, Wayland e barra na borda continuam pendentes de teste numa VM Ubuntu Desktop. Veja o roteiro em `ROADMAP.md`.

O harness Windows é `scripts/test-windows.ps1`; evite substituir por `cargo test` direto, pois o script prepara o manifesto Common Controls v6 exigido pelos testes Windows.

## Critério de migração

Registre resultados e limitações em `MIGRATION_STATUS.md`. Não declare paridade com base apenas na compilação: valide o fluxo correspondente no pacote Windows quando depender de comportamento do instalador, bandeja, notificações ou hardware. Testes físicos da Turing e fluxos que exigem contas reais devem permanecer explicitamente pendentes até serem executados com o equipamento ou a conta autorizada.

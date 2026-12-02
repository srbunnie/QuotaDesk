# Investigação — Janela de Terminal, Rate Limit e Ordem de Boot (`v0.5.0`)

**Data:** 2026-12-01  
**Base verificada:** `origin/main` (`5ea6aa0`, release `v0.5.0`)  
**Status:** Análise concluída · pronta para implementação em branch nova a partir de `origin/main` (ex.: `fix/no-console-and-rate-limits`)

---

## 1. Janela do terminal piscando no executável instalado (Windows)

- **Causa raiz:** em `apps/desktop/src-tauri/src/codex.rs` (`origin/main` linha `117`), `Command::new(executable)` executa `codex.exe app-server --stdio` **sem** a flag `CREATE_NO_WINDOW` (`0x0800_0000`).
- Como o binário release usa `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` (`main.rs:2`), o processo GUI não tem console próprio, e o Windows abre uma janela de terminal visível a cada execução do `codex_quota`.
- Em contraste, `antigravity.rs` (`origin/main` linhas `282–283`) já aplica `command.creation_flags(0x0800_0000)` ao `powershell.exe`. Entre todas as chamadas `Command::new` de Windows em `src-tauri/src`, apenas `codex.rs` está sem `CREATE_NO_WINDOW`.
- **Agravo em segundo plano:** `ui/dock.js` mantém um `setInterval` independente (padrão `15 s`) mesmo quando a janela principal está oculta (`panelVisible === false`), disparando `codex_quota` a cada `60 s` e fazendo o terminal piscar mesmo com o painel fechado.
- **Correção:** adicionar `#[cfg(windows)] { const CREATE_NO_WINDOW: u32 = 0x0800_0000; command.creation_flags(CREATE_NO_WINDOW); }` em `codex.rs` antes de `.spawn()`.

---

## 2. Risco de múltiplas consultas e rate limit / banimento

### Pontos encontrados em `origin/main` (`v0.5.0`)
1. **`mcp.rs` (OpenRouter / Magnific) sem cooldown em erro:** `McpQuotaCache::read_provider` grava o timestamp do cache apenas no ramo `Ok(snapshot)`. Em caso de falha (ex.: HTTP `429` ou timeout), cada ciclo da UI (`dock.js` / `loft.js`) repete a chamada imediatamente.
2. **Sem tratamento de HTTP `429` / `Retry-After` nem backoff exponencial:**
   - `cursor.rs` (2 POSTs por leitura em `https://api2.cursor.sh`: `GetCurrentPeriodUsage` + `GetPlanInfo`), `kimi.rs` (`https://api.kimi.com/coding/v1/usages`), `opencode.rs` (`https://opencode.ai/zen/go/v1/usage`) e `mcp.rs` não aplicam backoff em `429` / `5xx`.
   - `REFRESH_INTERVAL = 60s` para APIs web externas não oficiais é agressivo quando o app fica aberto o dia inteiro.
3. **Sem trava `in_flight` / cooldown para `force: true`:**
   - Chamadas simultâneas de `loft.js`, `dock.js` ou cliques seguidos em `F5` podem furar o cache ao mesmo tempo.
4. **Excesso de `refreshAllProviders(true)` em `ui/loft.js`:**
   - Em `origin/main:apps/desktop/ui/loft.js`, além do botão manual (`3940`), há 5 chamadas `refreshAllProviders(true)` pós-conexão/verificação (`2373`, `2503`, `2544`, `2582`, `2738`) que furam o cache de todos os provedores simultaneamente.
5. **Clima sem cache no backend (`weather.rs` / `lib.rs`):**
   - `refresh_weather` chama `weather::fetch_weather` direto na Open-Meteo (até 2 tentativas) e MET Norway sem cache em memória.
6. **Antigravity fechado:**
   - `DISCONNECTED_RETRY_INTERVAL = 10s` (`antigravity.rs`) dispara `powershell.exe` a cada 10 s quando fechado e a barra lateral ou Turing está ativo.

### Correções planejadas
- Criar um helper compartilhado `RefreshGate` em `provider_core.rs`:
  - Trava `in_flight` (singleflight) por provedor.
  - Cooldown mínimo de `15 s` mesmo com `force = true`.
  - Backoff exponencial em `429` / `5xx` (`2 min -> 5 min -> 15 min -> 30 min`, respeitando `Retry-After`).
- Aumentar `REFRESH_INTERVAL` de `cursor.rs`, `kimi.rs` e `opencode.rs` de `60 s` para `180 s` (3 min) com jitter leve, e cachear `GetPlanInfo` no `cursor.rs`.
- Registrar cooldown e backoff também no ramo `Err` de `mcp.rs`, com guarda `in_flight` por `connection.id`.
- Adicionar cache em memória de 15 min por coordenada arredondada para `weather.rs` / `refresh_weather`.
- Subir `DISCONNECTED_RETRY_INTERVAL` em `antigravity.rs` de `10 s` para `30 s`.

---

## 3. Lógica e ordem de inicialização (`ui/loft.js`)

Em `origin/main:apps/desktop/ui/loft.js`:
- `scheduleProviderPolling(refreshIntervalSeconds)` é chamado antes de carregar `window_preferences` (linha `2939`) e novamente depois (linha `3044`), cancelando e recriando 4 `setInterval`s separados (`745–770`).
- `render()`, `refreshStatuses()` e `startLoftAnimation()` também executam antes das preferências salvas serem aplicadas.
- **Melhoria planejada:** carregar `window_preferences` antes de renderizar/iniciar animação/agendar polling, mantendo `refreshAllProviders(true)` apenas no acionamento manual (`F5` / `#refresh-providers`) e `force = false` nos fluxos de conexão.

---

## 4. Próximos passos para amanhã

1. Criar branch limpa a partir de `origin/main`:
   ```powershell
   git fetch origin main
   git checkout -b fix/no-console-and-rate-limits origin/main
   ```
2. Aplicar as correções descritas acima em `codex.rs`, `provider_core.rs`, `cursor.rs`, `kimi.rs`, `opencode.rs`, `mcp.rs`, `antigravity.rs`, `weather.rs` / `lib.rs` e `ui/loft.js`.
3. Validar:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\scripts\test-windows.ps1
   npm --prefix apps/desktop run test:ui
   cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
   git diff --check
   powershell -ExecutionPolicy Bypass -File .\scripts\scan-leaks.ps1 -All
   ```
4. Testar o executável release instalado fora do terminal para confirmar ausência total de janela de console piscando.

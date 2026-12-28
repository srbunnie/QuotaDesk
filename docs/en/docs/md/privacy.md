# Privacy and security

QuotaDesk stores preferences and usage history on your device. It does not send prompts, call AI models or collect its own telemetry. Active data sources can make network requests as described below.

## What QuotaDesk reads

- **Codex:** account limits through `codex app-server` (`account/rateLimits/read`) and only event types/local metadata from session logs in `%USERPROFILE%\.codex\sessions`. The app extracts metadata without using message content for display, history or transmission. Only when you open **Usage history…** on the Codex card, QuotaDesk also queries Codex's local state database (`%USERPROFILE%\.codex\state_*.sqlite`) in read-only mode, and only the model, model provider, token counter and date columns of its threads. Titles, first messages, project folders and message content are never queried, and these totals are shown in the window without being saved by QuotaDesk.
- **Quotas for agents (optional):** access starts turned off. When you turn on **Allow access** (`Permitir consulta`) in **Settings › Accounts**, QuotaDesk writes how much is left on each account (Codex, Claude, Antigravity and the OpenRouter balance) to `quota-reader/snapshot.json`. The file has values, times and nicknames such as `codex:local`. For Codex, the app checks the account in use through `account/read` and keeps only a salted digest of the email. The CLI and the MCP server read that file on this computer, with no network, and stop giving numbers when the app is not looking after it. An agent can also ask for a new reading: it leaves an empty file in the same folder, and it is the app that queries the account, at most once a minute. See [Quotas for agents](agent-quotas.md).
- **Claude Code:** with the subscription turned on, QuotaDesk runs Claude Code's official `/usage` command every 5 minutes, in safe mode, and more often in the 10 minutes after a limit resets or when you or an agent you allowed ask for it: no tools, no MCP servers, no saved session and outside your project folders. This calls no models and uses none of your quota; if Claude Code reports any usage, the query stops until you reopen the app. Only the percentages and times are kept, and the rest of the answer is discarded. The fallback sources are the `claude-limits.json` written by the status line, the local history of the Claude app and, if you turn on **Use T3 Code limits** (`Usar cota do T3 Code`), the limits section of the default profile's cache in `%USERPROFILE%\.t3\caches\claudeAgent.json`. Everything else in that file (sign-in, models, commands) is ignored and nothing is written to T3 Code. From the local hooks, the app uses only the session id, the tool name, the type of notification and the folder name, and only in memory. **Configure status line** (`Configurar linha de status`) edits `%USERPROFILE%\.claude\settings.json` only when you click it, keeps your hooks and does not replace a custom status line.
- **Antigravity:** The official Antigravity CLI checks quotas using your existing sign-in. QuotaDesk receives only the quota information it needs. The internal server and session-token probing are disabled.
- **Cursor, Kimi Code and OpenCode Go:** Paused. This version does not read their credentials or query their services. Existing connections and history can be removed from the local profile.
- **Magnific and OpenRouter:** OpenRouter reads the account balance through its official MCP after browser OAuth authorization. The app calls only the balance tool. Magnific is paused pending confirmation of the terms for an automated monitor.
- **Anthropic API (optional):** sends only your Admin/Analytics key (entered manually) and requested date range directly to `https://api.anthropic.com` for 30-day usage aggregates. Never reads Claude Code credentials.
- **Figma:** public `status.figma.com` page only.

## Network

Codex, Claude Code and the Antigravity CLI contact their own providers with the sign-in you already have. QuotaDesk also makes direct requests to the services below.

- `mcp.openrouter.ai` (account balance, when connected);
- `api.anthropic.com` (only when you configure an optional **Anthropic API** connection);
- `status.figma.com` (public service status);
- `api.github.com` (only when you click **Check for updates** (`Verificar atualização`) in **Settings › About**: it asks for the latest public release and sends no identifier or account data);
- Online weather is paused. The app keeps saved preferences locally and sends neither coordinates nor searches to the weather services.

The hook listener binds strictly to loopback (`127.0.0.1:32871`) and rejects requests originating from web pages.

## Stored data

All local data lives inside **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`**:

| File | What it stores |
|---|---|
| `quotadesk.sqlite3` | Panel preferences, configured connections and the local usage history (see below); OAuth tokens and API keys are encrypted with **Windows DPAPI** (readable only by your Windows user on this machine) |
| `window-state.json` | Last panel coordinates and window state |
| `claude-statusline.ps1` / `claude-limits.json` | StatusLine script and latest percentage/reset snapshot written by Claude Code |
| `claude-use-t3-cache` | Empty marker file meaning you turned on **Use T3 Code limits**; delete it (or turn the option off) to stop reading |
| `claude-renewals.json` | When each Claude limit last reset, so an old number never looks current again |
| `claude-usage` | Empty folder the Claude query runs from, away from your projects |
| `quota-reader` | The quotas published for agents (`snapshot.json`), which accounts they can see (`access.json`, or `access-off.json` with access turned off) two empty lock files (`snapshot.lock` and `publisher.lock`) and, for a few seconds, an agent's request for a reading (`refresh-…`, also empty) |

**Usage history** (`usage_history` table in `quotadesk.sqlite3`, used by the **Usage history…** chart in the card menu): for each quota window read successfully it stores the reading's date and time, the provider, the window name, the percentage used, the US$ or credit amount when the provider reports one and the reset time. It does not store stale or failed readings, prompts, replies, session content or raw provider payloads. Unchanged values are stored at most every 5 minutes per window, and records older than 90 days are deleted automatically. To erase the history sooner, quit QuotaDesk and delete the local profile (see *Disconnect everything*). None of it leaves your machine.

> **Upgrading from v0.4.0 (.NET WinForms):** the legacy edition wrote to `%LOCALAPPDATA%\AIUsageMonitor`. The Tauri app keeps its isolated storage in `%LOCALAPPDATA%\com.quotadesk.opensource.dev`.

## Disconnect everything

1. In **Settings › Accounts**, click **More options** (`Mais opções`) on each account row and choose **Remove account** (`Remover conta`). This deletes the DPAPI-protected credentials from the local database.
2. To revoke access on the service side as well, remove authorization in your Magnific, OpenRouter or Anthropic dashboard.
3. To erase your entire local profile, quit QuotaDesk and delete `%LOCALAPPDATA%\com.quotadesk.opensource.dev`.

## When asking for help

Never attach `quotadesk.sqlite3`, `window-state.json`, legacy `*.dat` files, `settings.json` or screenshots showing tokens, emails or personal paths to issues and pull requests.

## Report a vulnerability

Do not open a public issue. Use **Security › Report a vulnerability** in the repository (GitHub private advisory) with details, reproduction steps and impact. Full repository rules live in [SECURITY.md](https://github.com/srbunnie/QuotaDesk/blob/main/SECURITY.md#english).

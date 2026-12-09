# Privacy and security

Everything runs locally on your machine: QuotaDesk never sends prompts, never calls AI models and never collects telemetry.

## What QuotaDesk reads

- **Codex:** account limits through `codex app-server` (`account/rateLimits/read`) and only event types/local metadata from session logs in `%USERPROFILE%\.codex\sessions`. Message content is never read. Only when you open **Usage history…** on the Codex card, QuotaDesk also queries Codex's local state database (`%USERPROFILE%\.codex\state_*.sqlite`) in read-only mode, and only the model, model provider, token counter and date columns of its threads. Titles, first messages, project folders and message content are never queried, and these totals are shown in the window without being saved by QuotaDesk.
- **Claude Code:** the `statusLine` cache saved to `claude-limits.json`, local Claude app history and local hooks. From hooks, it only uses the session id, tool name, notification type and folder name; nothing is sent out or stored permanently. If you turn on **Use T3 Code limits**, QuotaDesk reads only the limits section (percentages and reset times) of the default T3 Code profile's local cache, `%USERPROFILE%\.t3\caches\claudeAgent.json`. Everything else in that file (sign-in, models, commands) is ignored and nothing is written to T3 Code. The **Configure status line** button edits `%USERPROFILE%\.claude\settings.json` only when you click it, keeps your hooks and refuses to replace a custom status line.
- **Antigravity:** local server on `127.0.0.1`, reading the session token via process or discovery files in `%USERPROFILE%\.gemini\antigravity\daemon\hub_*.json` / `ls_*.json`. The token stays in memory only and is never written to disk or logs. When the local server does not answer, QuotaDesk may run the official `agy usage --json` command (read-only, no prompts sent, none of your credentials used).
- **Cursor, Kimi Code and OpenCode Go:** read-only local quota and reset readers.
- **Magnific and OpenRouter:** balance/key-reading tools only on their official MCPs (`mcp.magnific.com` and `mcp.openrouter.ai`), signed in by you via browser OAuth.
- **Anthropic API (optional):** sends only your Admin/Analytics key (entered manually) and requested date range directly to `https://api.anthropic.com` for 30-day usage aggregates. Never reads Claude Code credentials.
- **Figma:** public `status.figma.com` page only.

## Network

QuotaDesk initiates network requests exclusively to:

- `mcp.magnific.com` and `mcp.openrouter.ai` (official MCP balance when connected);
- `api.anthropic.com` (only when you configure an optional **Anthropic API** connection);
- `status.figma.com` (public service status);
- `api.github.com` (only when you click **Check for QuotaDesk updates** in **Settings › About**: it asks for the latest public release and sends no identifier or account data);
- Optional weather: `geocoding-api.open-meteo.com` (receives only the city name you search; typed coordinates skip geocoding), `api.open-meteo.com` and fallback `api.met.no` (receive coordinates rounded to ~1 km every 30 min, CC BY 4.0).

The hook listener binds strictly to loopback (`127.0.0.1:32871`) and rejects requests originating from web pages.

## Stored data (v0.5.0)

All local data lives inside **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`**:

| File | What it stores |
|---|---|
| `quotadesk.sqlite3` | Panel preferences, configured connections and the local usage history (see below); OAuth tokens and API keys are encrypted with **Windows DPAPI** (readable only by your Windows user on this machine) |
| `window-state.json` | Last panel coordinates and window state |
| `claude-statusline.ps1` / `claude-limits.json` | StatusLine script and latest percentage/reset snapshot written by Claude Code |
| `claude-use-t3-cache` | Empty marker file meaning you turned on **Use T3 Code limits**; delete it (or turn the option off) to stop reading |

**Usage history** (`usage_history` table in `quotadesk.sqlite3`, used by the **Usage history…** chart in the card menu): for each quota window read successfully it stores the reading's date and time, the provider, the window name, the percentage used, the US$ or credit amount when the provider reports one and the reset time. It does not store stale or failed readings, prompts, replies, session content or raw provider payloads. Unchanged values are stored at most every 5 minutes per window, and records older than 90 days are deleted automatically. To erase the history sooner, quit QuotaDesk and delete the local profile (see *Disconnect everything*). None of it leaves your machine.

> **Upgrading from v0.4.0 (.NET WinForms):** the legacy edition wrote to `%LOCALAPPDATA%\AIUsageMonitor`. The Tauri app keeps its isolated storage in `%LOCALAPPDATA%\com.quotadesk.opensource.dev`.

## Disconnect everything

1. Open **Settings › Connections › Manage** and click **Remove** on connections you want to delete (removes DPAPI credentials from the local database).
2. To revoke access on the service side as well, remove authorization in your Magnific, OpenRouter or Anthropic dashboard.
3. To erase your entire local profile, quit QuotaDesk and delete `%LOCALAPPDATA%\com.quotadesk.opensource.dev`.

## When asking for help

Never attach `quotadesk.sqlite3`, `window-state.json`, legacy `*.dat` files, `settings.json` or screenshots showing tokens, emails or personal paths to issues and pull requests.

## Report a vulnerability

Do not open a public issue. Use **Security › Report a vulnerability** in the repository (GitHub private advisory) with details, reproduction steps and impact. Full repository rules live in [SECURITY.md](https://github.com/srbunnie/QuotaDesk/blob/main/SECURITY.md#english).

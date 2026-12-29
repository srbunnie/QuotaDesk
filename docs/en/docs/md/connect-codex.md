# Connect Codex

Just have Codex installed and signed in with your ChatGPT account: the card appears on its own.

**Shows:** the 5-hour and weekly limits of your ChatGPT plan, available reset credits (`↻ N`), and whether Codex is working.

## Step by step

1. Install Codex: the CLI (`npm i -g @openai/codex`) or the desktop app.
2. Sign in with your ChatGPT account (`codex login` in the terminal or through the app).
3. Open QuotaDesk. The Codex card shows up automatically.

## Where the data comes from

QuotaDesk runs `codex app-server` in the background and only queries account limits (`account/rateLimits/read`), including 5-hour window, weekly window and extra reset credits when provided. Activity comes strictly from event types in local session logs under `%USERPROFILE%\.codex\sessions` (command, edit, reasoning).

Message content is never read, and nothing is sent to any model.

**Frequency:** follows the interval in **Settings › Accounts** (`Contas`), with at most one query per minute to Codex. With **Quotas for agents** (`Cotas para agentes`) on, there are up to four per minute right after a limit resets, for 2 minutes at most, to find the new one quickly. To read right away, use `F5` or the card menu. If a reading fails, the card keeps the last one marked as stale and never invents numbers.

## If it doesn't show up

| Message on the card | What to do |
|---|---|
| *Codex CLI not found.* | QuotaDesk searches for `codex.exe` in `PATH` and `%LOCALAPPDATA%\OpenAI\Codex\bin`. If it's elsewhere, set the `AI_MONITOR_CODEX_EXE` environment variable to the full `codex.exe` path and restart QuotaDesk. |
| *O Codex não está liberando o uso do plano, mesmo com cota sobrando.* (Codex is not allowing the plan's usage) | Codex itself refused the usage. On team plans it may be a workspace limit: talk to whoever manages it. The card still shows the limits, but [agents](agent-quotas.md) go without them until Codex allows usage again. |
| *No limit window available.* | API key logins do not have 5-hour or weekly subscription limits. Sign in with your ChatGPT account. |
| *Could not read the Codex limits.* | Run `codex` once in a terminal to verify your login is valid, then choose **Refresh usage** (`Atualizar consumo`) in the card menu (`⋯`). |

To hide Codex if you don't use it: **Settings › Cards** (`Cartões`), toggle its switch off, or use **Hide this tool** (`Ocultar esta ferramenta`) in the card's `⋯` menu.

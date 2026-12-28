[Português](../tutoriais/conectar-ferramentas.md) · **English**

# Connect each tool

QuotaDesk reads what each tool already stores or reports on your computer. It never reads the sign-in of Claude Code or Codex. If you are already signed in to them, almost everything shows up on its own.

The app is in Portuguese, so this page gives the name on screen next to each option.

| Tool | What you do | Time |
|---|---|---|
| [Codex](#codex) | Have Codex installed and signed in | — |
| [Claude Code](#claude-code) | Have Claude Code installed and signed in | — |
| [Antigravity](#antigravity) | Have the official CLI installed and signed in, on Windows | — |
| [OpenRouter](#openrouter) | Click **Connect** (`Conectar`) and sign in in your browser | 1 min |
| [Anthropic API](#anthropic-api) | Paste an Admin key (optional) | 2 min |
| [Figma](#figma) | Nothing | — |

Magnific, Cursor, Kimi Code and OpenCode Go are paused. If you have an old account for one of them, click **Remove** (`Remover`) on its row.

Where to find the actions mentioned below:

- **Settings** (`Configurações`)**:** the gear at the top of the panel, or a right-click on the icon near the clock.
- **Accounts** (`Contas`)**:** the first settings tab. Each row shows the state of the reading and one main action. The rest is under **More options** (`Mais opções`).
- **Card menu:** the `⋯` button in the corner of each card in the panel.

To hide a tool you don't use, turn its switch off in **Settings › Cards** (`Cartões`).

---

## Codex

**Shows:** the 5-hour and weekly limits of your ChatGPT plan, and whether Codex is working.

1. Install Codex: the CLI (`npm i -g @openai/codex`) or the desktop app.
2. Sign in with your ChatGPT account (`codex login` in the terminal, or through the app).
3. Open QuotaDesk. The Codex card shows up on its own.

**Where the data comes from:** QuotaDesk starts `codex app-server` in the background and only asks for the account limits. Activity comes from the event types in the session logs in `%USERPROFILE%\.codex\sessions`. Message content is never read, and nothing is sent to the model.

**If it doesn't show up:**

| Message on the card | What to do |
|---|---|
| *Codex CLI não encontrado* (not found) | QuotaDesk looks for `codex.exe` in `PATH` and in `%LOCALAPPDATA%\OpenAI\Codex\bin`. If it's somewhere else, create the environment variable `AI_MONITOR_CODEX_EXE` with the full path to `codex.exe` and reopen QuotaDesk. |
| *Nenhuma janela de cota disponível* (no limits) | With an API key login there is no 5-hour or weekly limit to show. Sign in with your ChatGPT account. |
| *Não foi possível ler os limites do Codex* (could not read) | Run `codex` once in the terminal to check that your login is valid. Then use **Refresh usage** (`Atualizar consumo`) in the card menu. |

More details in [Connect Codex](../docs/en/docs/md/connect-codex.md).

---

## Claude Code

**Shows:** the 5-hour and weekly limits, with their reset times.

1. Install Claude Code 2.1.273 or newer with the [official installer](https://code.claude.com/docs/en/setup) and sign in with your account.
2. In QuotaDesk, open **Settings › Accounts**. If Claude is not on the list, click **+ Add account** (`+ Adicionar conta`) and choose **Assinatura Claude**.
3. Click **Check now** (`Verificar agora`).

**Where the data comes from:** every 5 minutes, QuotaDesk runs Claude Code's official `/usage` command in safe mode. It needs no open terminal, calls no models and spends no quota. If the query fails, the most recent reading among the status line, the T3 Code cache and the Claude app history is used.

**Live state (optional):** with hooks, the character works when Claude works, and Windows tells you when it is waiting for you. Copy the `hooks` block from the [template](../apps/desktop/claude-code-hooks.template.json) into Claude Code's `settings.json`, without deleting the hooks you already have, and open a new session.

**If it doesn't show up:**

| What you see | What to do |
|---|---|
| *Claude Code não encontrado neste computador* (not found) | Install it with the official installer. QuotaDesk looks for `claude.exe` in `%USERPROFILE%\.local\bin` and in `PATH`. |
| *Esta versão do Claude Code não informa a cota* (version too old) | Update to 2.1.273 or newer and click **Check now**. |
| *Consulta do Claude suspensa até reiniciar* (query suspended) | Claude Code reported usage during the query. Close and open QuotaDesk. |
| *Porta local 32871 ocupada* (port busy) | Another program, or another copy of QuotaDesk, uses the hooks port. Close it and reopen QuotaDesk. |

**Privacy:** QuotaDesk does not read Claude's sign-in, conversations or projects. From the hooks it uses only the session id, the tool name, the type of notice and the folder name, and only in memory.

The fallback sources and the status line steps are in [Connect Claude Code](../docs/en/docs/md/connect-claude.md).

---

## Antigravity

**Shows:** the limit of each model group, such as Gemini and Claude.

1. Sign in to the Antigravity CLI and check that `agy usage --json` returns the limits.
2. In QuotaDesk, open **Settings › Accounts**. If Antigravity is not on the list, click **+ Add account** (`+ Adicionar conta`). Then click **Check now** (`Verificar agora`).

**Where the data comes from:** only from the official CLI, with the sign-in you already have. QuotaDesk looks for `agy.exe` in `%LOCALAPPDATA%\agy\bin`, the official installer's folder, and then in `%USERPROFILE%\.gemini\bin`, from older versions.

---

## OpenRouter

**Shows:** your balance in US$, spending per day and a forecast of when the balance runs out.

1. Open **Settings › Accounts**. If OpenRouter is not on the list, click **+ Add account** (`+ Adicionar conta`). Then click **Connect** (`Conectar`).
2. Sign in to OpenRouter in your browser and authorize.
3. Return to QuotaDesk.

**Where the data comes from:** OpenRouter's official MCP (`mcp.openrouter.ai/mcp`). The login is stored in the local database, protected by Windows. The key it creates has a US$ 0 limit on purpose: it can only read the balance.

**The login lasts 7 days.** OpenRouter does not renew it on its own. When the account shows *Login vencido* (login expired), click **Reconnect** (`Reconectar`).

**If it doesn't show up:** after a network failure, QuotaDesk retries on its own and keeps the last reading, marked as stale. On an organization account, check your workspace permissions in OpenRouter.

---

## Anthropic API

**Shows:** what your organization spent in the last 30 days, in US$. It is optional and separate from the Claude subscription: both can be on.

1. In **Settings › Accounts**, click **+ Add account** (`+ Adicionar conta`) and choose **Anthropic API**.
2. Paste an Admin key of your organization. Windows protects it.

**Where the data comes from:** the official administration API. QuotaDesk sends only the key and the date range to `api.anthropic.com`. The amount covers every app and person in the organization, not just Claude Code. Without an organization key, leave this account out.

---

## Figma

**Shows:** whether the **Figma Agent** service is operational, degraded or down.

There's nothing to set up. QuotaDesk reads the public `status.figma.com` page once an hour. This is the global service status: it doesn't check your account's credits or tasks.

---

## What each account reports

| Account | What it reports | What it does not |
|---|---|---|
| Codex | Plan limits and extra resets | Tokens and cost |
| Claude subscription | Plan limits | Tokens, cost or subscription price |
| Anthropic API | Organization cost in US$ (30 days) | Pro or Max plan limits |
| Antigravity | Limits per model group | Tokens and cost |
| OpenRouter | Credit balance and spending pace | Cost per model |
| Figma | Service status | Usage or limits of your account |

QuotaDesk does not estimate cost from price tables. When the source does not report a value, it stays empty, which does not mean zero.

## Let your agents see the quotas

Claude Code, Codex and T3 Code can check how much is left on each account before they start a task. Turn on **Allow access** (`Permitir consulta`) in **Settings › Accounts** and follow [Quotas for agents](../docs/en/docs/md/agent-quotas.md).

## Where your data lives and how to disconnect everything

Everything lives in **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`**. To disconnect an account, use **More options › Remove account** (`Mais opções › Remover conta`) on its row. To revoke access on the service side as well, remove the authorization on the tool's site. To erase everything, quit QuotaDesk and delete the folder above.

Never attach these files to issues: see [SECURITY.md](../SECURITY.md#english).

Missing a tool? See [how to add a new one](../AGENTS.md#tutorial-legado-adicionar-uma-ferramenta-no-winforms) (in Portuguese).

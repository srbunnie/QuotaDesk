[Português](../tutoriais/conectar-ferramentas.md) · **English**

# Connect each tool

QuotaDesk reads what each tool already stores or exposes on your machine. It doesn't ask for an API key and doesn't read other tools' credentials. Three tools work on their own: Codex, Antigravity and Figma. Claude Code needs a one-time setup. Magnific and OpenRouter need a browser login.

| Tool | What you do | Time |
|---|---|---|
| [Codex](#codex) | Have Codex installed and signed in | — |
| [Claude Code](#claude-code) | Paste a snippet into Claude Code's `settings.json` | 5 min |
| [Antigravity](#antigravity) | Keep Antigravity open | — |
| [Magnific](#magnific) | **Connect Magnific** and sign in in your browser | 1 min |
| [OpenRouter](#openrouter) | **Connect OpenRouter** and sign in in your browser | 1 min |
| [Figma](#figma) | Nothing | — |

To hide a tool you don't use: **Settings › Connections**, toggle its switch off (or **Hide tool** in the card `⋯` menu).

Where to find the actions mentioned below:

- **Tray menu:** right-click the QuotaDesk icon near the clock.
- **Connections / Onboarding:** **Settings › Connections › + Add** or **Manage** (plus the welcome dialog when configuring a new profile).
- **Card menu:** the `⋯` button in the corner of each card in the panel.
- **Settings:** the gear button at the top of the panel (6 tabs: General, Connections, Monitors, Appearance, Alerts and Data).

---

## Codex

**Shows:** the 5-hour and weekly limits of your ChatGPT plan, and whether Codex is working.

1. Install Codex: the CLI (`npm i -g @openai/codex`) or the desktop app.
2. Sign in with your ChatGPT account (`codex login` in the terminal, or through the app).
3. Open QuotaDesk. The Codex card shows up on its own.

**Where the data comes from:** QuotaDesk starts `codex app-server` in the background and only asks for the account limits. Activity comes from the event types in the session logs in `%USERPROFILE%\.codex\sessions` (command, edit, reasoning), and the title in the character's speech bubble is the conversation name from Codex's own index. Message content is never read, and nothing is sent to the model.

**If it doesn't show up:**

| Message on the card | What to do |
|---|---|
| *Codex CLI not found.* | QuotaDesk looks for `codex.exe` in `PATH` and in `%LOCALAPPDATA%\OpenAI\Codex\bin`. If it's somewhere else, create the environment variable `AI_MONITOR_CODEX_EXE` with the full path to `codex.exe` and reopen QuotaDesk. |
| *No limit window available.* | With an API key login there is no 5-hour or weekly limit to show. Sign in with your ChatGPT account. |
| *Could not read the Codex limits.* | Run `codex` once in the terminal to check that your login is valid, then choose **Refresh usage** in the card menu. |

---

## Claude Code

**Shows:** the 5-hour and weekly limits (exact), the live status of each session and the permission requests or questions waiting for you.

Claude Code has three sources, from most to least accurate:

1. **Claude Code statusLine in the terminal:** exact percentages and reset times.
2. **Claude app (desktop) history:** samples every ~15 min. QuotaDesk uses it on its own when there is no statusLine and marks the values with `~` (estimated). The file is the Claude app's `plan-usage-history.json`: in `%APPDATA%\Claude\` on Windows and in `~/Library/Application Support/Claude/` on macOS. The Claude app only records samples while it is open.
3. **Hooks:** tell you in real time whether a session is working, waiting for you or idle.

The steps below turn on sources 1 and 3.

## Advanced option: official usage API (not implemented yet)

There is a fourth way to get the exact limit without depending on the terminal or the app: query `GET https://api.anthropic.com/api/oauth/usage` with the token Claude Code keeps in `%USERPROFILE%\.claude\.credentials.json`. Other monitors, such as Codenotch, use it, and it returns the percentages and reset times of the 5-hour and weekly windows, about every 5 min.

> **⚠️ Warning:** this option **reads a credential** that belongs to another tool and sends it to Anthropic. That goes against QuotaDesk's current rule of not reading credentials, and it is **not available** in the current versions. If it is added, it will be off by default and turned on only by you.
>
> - The token would stay only in QuotaDesk's memory: it would not be saved, copied or logged.
> - An expired token would not be sent. Only terminal Claude Code renews the file; Claude Code inside the desktop app does not update it, and the reading would go back to *old*.
> - The endpoint is not publicly documented and may change or rate-limit requests (a 429 response) without notice.
> - On failure, the card would show the last reading marked as old, never an invented number.

### 1. Find the `statusLine` script

When you launch QuotaDesk **v0.5.0**, it creates and maintains the script automatically at:

- `%LOCALAPPDATA%\com.quotadesk.opensource.dev\claude-statusline.ps1`

Note the full path with your Windows username, for example `C:\Users\<your-user>\AppData\Local\com.quotadesk.opensource.dev\claude-statusline.ps1`.

On macOS the script is written in `sh` and lives at `~/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh`. It reads the JSON with `plutil`, which ships with macOS: no `jq` or Python needed.

> If you upgraded from `.NET 10.0` (`0.4.0`), make sure `settings.json` does not still point to legacy folders (`Desktop\Git Projects\...` or `%LOCALAPPDATA%\Programs\QuotaDesk`).

### 2. Edit Claude Code's `settings.json`

1. Close active Claude Code sessions.
2. Back up `%USERPROFILE%\.claude\settings.json` (create `{}` if missing).
3. Point `statusLine` to the script in `com.quotadesk.opensource.dev`, doubling backslashes `\\`:

```json
"statusLine": {
  "type": "command",
  "command": "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"C:\\Users\\<your-user>\\AppData\\Local\\com.quotadesk.opensource.dev\\claude-statusline.ps1\""
}
```

On macOS the file is `~/.claude/settings.json` and the entry looks like this (the shell expands `$HOME`):

```json
"statusLine": {
  "type": "command",
  "command": "/bin/sh \"$HOME/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh\""
}
```

If you also want real-time pending alerts and animations, merge the `hooks` section from `claude-settings-additions.template.json` without overwriting your existing hooks. Claude Code accepts one `statusLine`.

### 3. Check it

1. With QuotaDesk running, open Claude Code **in the terminal** and send any message.
2. The Claude card displays limits without `~` and writes `claude-limits.json` to the profile folder (`%LOCALAPPDATA%\com.quotadesk.opensource.dev\` on Windows, `~/Library/Application Support/com.quotadesk.opensource.dev/` on macOS). The terminal status line shows `Claude 5h: N% restante`.
3. While Claude works, the character types; when it asks for permission, the bell icon lights up with the pending counter and Windows notifies you.

### Keep the limit up to date without opening the terminal

The *Code* tab of the Claude app and the chat don't run the statusLine. When you want the exact limit, use the Claude card menu › **Open Claude Code in the terminal**: any message refreshes it.

**If it doesn't show up:**

| Symptom | What to do |
|---|---|
| *No quota data. Open the Claude app (desktop) or use Claude Code in the terminal.* | Use Claude Code in the terminal once (statusLine) or open the Claude app (estimated history). |
| Limits with `~` and *statusLine data expired.* | The statusLine hasn't run for more than 30 min. Open Claude Code in the terminal (card menu › *Open Claude Code in the terminal*). |
| *Local port 32871 busy* | Another program is using the hooks port, or there are two copies of QuotaDesk installed. Close the other one and reopen. |
| Status never changes (*no events received yet*) | The hooks aren't in the right `settings.json`, or Claude Code was opened before the edit. Reopen Claude Code. |

**Privacy:** from the hooks, QuotaDesk only uses the session id, the tool name, the notification type and the folder name. Prompts and answers are never read or saved. The character's real speech ("Editing a file") comes only from the tool name; turn it off in **Settings › Alerts › Real agent speech**.

---

## Antigravity

**Shows:** the limit per model group (for example Gemini, and Claude and GPT).

1. Open Google Antigravity and sign in.
2. That's it. QuotaDesk finds Antigravity's local server and reads the limit and status every minute (while Antigravity is closed, it retries every 30 seconds).

**Where the data comes from:** QuotaDesk only accepts the `language_server` process from the Antigravity install folder, and only talks to it over `127.0.0.1`. The token for this local session stays in memory and is never saved. On macOS it looks for the `language_server` inside `Antigravity.app` (in `/Applications` or `~/Applications`) with the system `ps`, and for its local ports with `lsof`; the discovery files live in `~/.gemini/antigravity/daemon/`.

**If it doesn't show up:** *Open Antigravity to read the limit.* means it's closed or still starting. While Antigravity is closed, the card shows the last reading marked as old.

---

## Magnific

**Shows:** your credit balance, how much you spend per day and when the balance runs out at that pace. It appears on the **Creative** card.

1. Open **Settings › Connections › + Add** (or use the card `⋯` / tray menu).
2. Your browser opens Magnific's official login. Sign in and authorize access.
3. Return to QuotaDesk. The balance appears in a few seconds.

**Where the data comes from:** Magnific's official MCP (`mcp.magnific.com`), using only balance-reading tools. The OAuth token lives in `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3`, encrypted with Windows DPAPI.

**Switch accounts:** card menu › **Switch account…** or **Settings › Connections › Manage**. If the browser signs straight back into the same account, sign out on the Magnific site first.

**If it doesn't show up:**

| Message | What to do |
|---|---|
| *Connect or re-authorize Magnific…* | Login expired or revoked. Connect again. |
| *Could not read the Magnific credits…* | Network or service failure. The card keeps the last reading marked as stale. |

---

## OpenRouter

**Shows:** your balance in US$, spending per day and a forecast of when the balance runs out.

1. Open **Settings › Connections › + Add** (or use the card `⋯` / tray menu).
2. Sign in to OpenRouter in your browser and authorize.
3. Return to QuotaDesk.

**Where the data comes from:** OpenRouter's official MCP (`mcp.openrouter.ai/mcp`). The OAuth token lives in `%LOCALAPPDATA%\com.quotadesk.opensource.dev\quotadesk.sqlite3`, encrypted with Windows DPAPI.

**Switch accounts:** card menu › **Switch account…** or **Settings › Connections › Manage**.

**If it doesn't show up:** *Connect or re-authorize OpenRouter…* asks you to sign in again. *Could not read the OpenRouter balance* retries automatically and keeps the last reading.

**The login lasts 7 days.** OpenRouter does not renew it by itself: after a week, choose **Connect OpenRouter** again. The key created has a US$ 0 limit on purpose: it can only read the balance.

**Organization accounts and personal keys:** if the key belongs to an organization workspace where you are not an admin, QuotaDesk automatically falls back to `get-current-key` on the official MCP to inspect your key's limit and spend. If neither returns accessible balance data, connect your personal (`Default`) workspace or ask an organization admin to authorize.

---

## Figma

**Shows:** whether the **Figma Agent** service is operational, degraded or down.

There's nothing to set up. QuotaDesk reads the public `status.figma.com` page once an hour. This is the global service status: it doesn't check your account's credits or tasks.

---

## Extras

- **Real weather in the window:** **Settings › Connections › Weather** — search your city or enter coordinates (`-23.55, -46.63`). Free data from **Open-Meteo** with **MET Norway** fallback (receives position rounded to ~1 km only).
- **Mini monitor & Simulator:** **Settings › Monitors › Second screen (mini monitor)** or **Open preview (Turing 3.5" Simulator)**. Close the USB screen manufacturer's software first. Customize providers per page (1, 2 or 3), typography scale and character visibility for distance reading.

## Where your data lives and how to disconnect everything

Everything lives in **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`** (`quotadesk.sqlite3` with DPAPI-encrypted tokens and `window-state.json`). To disconnect Magnific, OpenRouter or Anthropic API, use **Settings › Connections › Manage › Remove** (or close QuotaDesk and delete that folder). To revoke access remotely as well, remove authorization in each service's dashboard.

Never attach these files to issues: see [SECURITY.md](../SECURITY.md#english).

Missing a tool? See [how to add a new one](../AGENTS.md#tutorial-adicionar-uma-ferramenta) (in Portuguese).

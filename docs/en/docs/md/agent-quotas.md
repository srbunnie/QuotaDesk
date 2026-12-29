# Quotas for agents

Let Claude Code, Codex and T3 Code see how much is left on each account before they start a task.

QuotaDesk already tracks your quotas. With this option on, the agents on this computer get the same numbers in one short answer, with no browser, no password and no quota spent. Access starts turned off and exists only on Windows. The app is in Portuguese, so button names appear here as they do on screen.

This feature requires [QuotaDesk 0.6.0 or later on Windows](install.md).

## 1. Turn access on

1. Open **Configurações › Contas**.
2. Under **Cotas para agentes**, turn on **Permitir consulta**.
3. Wait for the list to fill. It shows exactly what agents receive.

QuotaDesk links the Codex account in use at that moment. If you sign in with another one later, the Codex row tells you and offers **Vincular esta conta**. Until then agents get no Codex number, rather than one from the wrong account.

For Claude, agents get Claude Code's answer to the official query or, if you turned that option on, the T3 Code cache. The status line and the Claude app appear only on the card.

## 2. Add QuotaDesk to the agent

The easiest way is to ask the agent itself:

1. Click **Copiar configuração**.
2. Paste it into a conversation and write *add this MCP server*.
3. Start a new conversation. The ones already open cannot see the server.

To do it by hand, follow the step for your tool.

**Claude Code**, in PowerShell:

```powershell
claude mcp add --scope user quotadesk -- "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" mcp --stdio
```

**Codex**, in PowerShell:

```powershell
codex mcp add quotadesk -- "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" mcp --stdio
```

**T3 Code:** in settings, open **MCP servers** and click **Add server**. The name is `quotadesk`, the command is the path to `quotadesk-cli.exe` and there are two arguments: `mcp` and `--stdio`. If you already added the server to Claude Code or Codex, it shows up in the list of servers your agents use and you only click **Add**.

The path above is the one used by the regular installer. With the PowerShell command the file is in `%LOCALAPPDATA%\Programs\QuotaDesk`. With the MSI it is in `%ProgramFiles%\QuotaDesk`. When in doubt, use the path from **Copiar configuração**.

## 3. Ask

Write *how much of my quotas is left?* The agent calls the `quota_status` tool and gets something like this (made-up data):

```json
{
  "v": 1,
  "collector": "active",
  "routes": {
    "claude:local": {
      "5h": 35.0,
      "7d": 71.0,
      "state": "fresh",
      "expires_at": "2026-12-28T15:59:10Z",
      "account": "local_login",
      "billing": "subscription"
    },
    "openrouter:local": {
      "balance": null,
      "state": "unavailable",
      "expires_at": null,
      "account": "local_login",
      "billing": "prepaid"
    }
  }
}
```

| Field | What it says |
|---|---|
| `5h` and `7d` | How much is **left**, in %, of the overall 5-hour and weekly limits. A limit on a single model does not appear here |
| `balance` | How much prepaid credit is left, in USD |
| `null` | No number to rely on right now. It never means zero |
| `state` | `fresh`: every number is valid now. `partial`: only the ones shown. `unavailable`: none |
| `expires_at` | How long the numbers are valid |
| `collector` | `active`: QuotaDesk is looking after the data. `inactive`: it is not, and nothing should be used |
| `account` | `confirmed`: Codex account checked. `local_login`: the account in use in the tool, which QuotaDesk does not check |

The full answer (`compact: false`) also has when each window resets, the source and the time of the reading.

### Ask for a new reading

QuotaDesk keeps the numbers up to date by itself. When the decision depends on the value right now, the agent can ask for another reading in the same call, with `refresh: true`. The answer comes when the reading ends: usually a few seconds, and never more than 30.

- Only accounts measured more than 1 minute ago are read again. Several agents asking at the same time share one reading.
- `not_refreshed` lists the routes left without a new number. The last one still stands for them, for as long as it is valid.

## Use it to split the work

Paste this rule into your agents' instructions, such as `CLAUDE.md` or `AGENTS.md`:

```text
Before delegating a task or switching models, call quota_status with compact: true.
If the task is long, also use refresh: true, to decide with the number of right now.
Choose only among routes with state "fresh" and room left in both 5h and 7d.
If a number is null, or collector is "inactive", treat the quota as unknown and say so.
The answer shows what is left. It does not authorize spending and does not reserve quota.
```

In scripts, the same query works without an agent:

```powershell
& "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" quota --all --compact
& "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" quota --allow codex:local,claude:local --json
& "$env:LOCALAPPDATA\QuotaDesk\quotadesk-cli.exe" quota --all --compact --refresh
```

The exit code is `0` when every requested route is current, `4` when a number is missing and any other value on error.

## How long each number is valid

| Account | Valid for |
|---|---|
| Codex | 3 minutes |
| Antigravity | 5 minutes |
| Claude | 10 minutes |
| OpenRouter | 20 minutes |

QuotaDesk reads again before that, even with the panel hidden in the tray. A single failure does not take the number away. If the tool stops answering, the number leaves the answer instead of growing old.

When a limit resets, the old number goes away at once and the field stays `null` until the tool shows the new limit. That usually takes less than a minute.

## More than one computer

Each computer reads its own accounts, through its own QuotaDesk. In the full answer, `environment_id` says which one the reading came from. Two computers with the same account show the same quota: do not add them up. QuotaDesk does not reserve quota across computers.

## If it does not work

| What you see | What to do |
|---|---|
| `local_unavailable` | Turn on **Permitir consulta** in **Configurações › Contas** |
| `collector: "inactive"` | Open QuotaDesk. If it is already open, the Contas tab says what is missing |
| `scope_denied` | The requested route is not in your configuration. Ask for all of them, without `allow` |
| *A conta em uso não é a vinculada* | Click **Vincular esta conta** or go back to the previous account in Codex |
| *Entre no Codex com sua conta do ChatGPT* (sign in with ChatGPT) | Codex is signed out or uses an API key, which does not have these limits |
| *Sem leitura* (no reading) for Claude, with a number on the card | The number is from the status line or the Claude app. Install or update [Claude Code](connect-claude.md) |
| *Sem leitura* (no reading) for Codex, with a number on the card | Codex is refusing the plan's usage, even with quota left. See [Connect Codex](connect-codex.md) |
| *Não conectada* | Add or enable the account in **Configurações › Contas** |
| *Mais de uma conta ligada* | Keep only one account of that tool enabled |
| The agent cannot find the tool | Start a new conversation after adding the server or updating QuotaDesk |

## Privacy

The answer has percentages, balance, times and nicknames such as `codex:local`. It has no email, key, conversation or project. The reader looks at a local file, does not access the network and spends no quota. When an agent asks for a new reading, it is QuotaDesk that queries the account, the same way it already does by itself. When you turn **Permitir consulta** off, agents stop getting numbers right away. See [Privacy](privacy.md).

To remove the server from your agents:

```powershell
claude mcp remove quotadesk --scope user
codex mcp remove quotadesk
```

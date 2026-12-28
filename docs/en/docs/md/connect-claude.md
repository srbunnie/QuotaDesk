# Connect Claude Code

Just have Claude Code installed and signed in: QuotaDesk reads the limits on its own, with no terminal open and without using any of your quota.

**Shows:** the 5-hour and weekly limits, with their reset times. With one optional step, it also shows the state of each session and the requests waiting for you.

## Step by step

1. Install Claude Code 2.1.273 or newer with the [official installer](https://code.claude.com/docs/en/setup) and sign in with your account.
2. In QuotaDesk, open **Settings › Accounts** (`Contas`). If Claude is not on the list, click **+ Add account** (`+ Adicionar conta`) and choose **Assinatura Claude**.
3. Click **Check now** (`Verificar agora`).

To see your version, run `claude --version` in the terminal.

## Where the data comes from

QuotaDesk asks Claude Code itself, with the official `/usage` command in safe mode:

- every 5 minutes. If it fails, it tries again after 1 minute. When a limit resets, it asks every 15 seconds for up to 2 minutes, and then every minute for 8 more, until it sees the new one. You, with `F5`, or an agent you allowed can ask sooner, up to once a minute;
- with no tools, no MCP servers, no saved session and outside your project folders;
- without using your quota. If Claude Code reports any usage, the query stops until you reopen QuotaDesk.

Only the percentages and times are kept. The rest of the answer is discarded, and your sign-in is never read.

## Other sources

If the query goes 10 minutes without an answer, the card uses the first of these sources with a newer reading than that. They are all on your computer, and two are never mixed. When a limit resets, the old percentage goes away until the next reading.

| Source | How to turn it on | What to expect |
|---|---|---|
| **T3 Code cache** | **More options** (`Mais opções`) › **Use T3 Code limits** (`Usar cota do T3 Code`) | What T3 Code last read in its default profile. Check first that it is the same account |
| **Status line** | **More options** (`Mais opções`) › **Configure status line** (`Configurar linha de status`) | Arrives with each Claude Code reply in the terminal. An idle session may repeat an old number |
| **Claude app** | Nothing, just keep the app open | Approximate. One sample every 15 minutes, with no reset time: on its own, it cannot tell that a limit has reset. It may belong to another account |

The last two appear only on the card. [Agents](agent-quotas.md) get just the official query and the T3 Code cache.

**Configure status line** adds the `statusLine` key to Claude Code's `settings.json` and keeps your hooks. If you already have your own status line, it stays as it is. Then open a new Claude Code session.

To do it by hand, point the key to the script QuotaDesk keeps in its profile folder. On Windows, edit `%USERPROFILE%\.claude\settings.json` and replace `<your-user>` with your username:

```json
"statusLine": {
  "type": "command",
  "command": "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"C:\\Users\\<your-user>\\AppData\\Local\\com.quotadesk.opensource.dev\\claude-statusline.ps1\""
}
```

On macOS, edit `~/.claude/settings.json`:

```json
"statusLine": {
  "type": "command",
  "command": "/bin/sh \"$HOME/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh\""
}
```

If you came from version 0.4.0, make sure the key does not point to the old folder.

## Live session state (optional)

With hooks, the character works when Claude works, and Windows tells you when it is waiting for you.

1. Open the [hooks template](https://github.com/srbunnie/QuotaDesk/blob/main/apps/desktop/claude-code-hooks.template.json).
2. Copy the `hooks` block into Claude Code's `settings.json`, without deleting the hooks you already have.
3. Open a new Claude Code session.

The events go only to `127.0.0.1:32871`, inside your computer.

## Anthropic API cost (optional)

In **+ Add account**, choose **Anthropic API** and paste an Admin key. The card then shows the last 30 days of spending, apart from the subscription. Windows protects the key.

## If it doesn't show up

| What you see | What to do |
|---|---|
| *Claude Code não encontrado neste computador* (not found) | Install it with the official installer. QuotaDesk looks for `claude.exe` in `%USERPROFILE%\.local\bin` and in `PATH`. |
| *Esta versão do Claude Code não informa a cota* (version too old) | Update to 2.1.273 or newer and click **Check now**. |
| *Consulta do Claude suspensa até reiniciar* (query suspended) | Claude Code reported usage during the query. Close and open QuotaDesk. |
| *Porta local 32871 ocupada* (port busy) | Another program, or another copy of QuotaDesk, uses the hooks port. Close it and reopen QuotaDesk. |
| The character never changes | Check that the `hooks` block is in `settings.json` and open a new Claude Code session. |

## Privacy

QuotaDesk does not read Claude's sign-in, conversations or projects. From the query and the status line it keeps only the time, the percentage and the reset. From the hooks, only the session id, the tool name, the type of notice and the folder name, and only in memory. See [Privacy](privacy.md).

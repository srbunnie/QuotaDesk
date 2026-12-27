<div align="center">

[Português](README.md) · **English**

![QuotaDesk: the office with a room for each AI](docs/assets/loft-banner.jpg)

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4)
![Tauri](https://img.shields.io/badge/Tauri-2%20%C2%B7%20Rust-24C8DB)
![License](https://img.shields.io/badge/license-MIT-green)
![Version](https://img.shields.io/badge/version-0.5.1-orange)

**See how much of each AI you can still use, without opening any of them. An animated office sits in the corner of your screen: each AI has a character that works when the AI works, calls you when it needs you and warns you before the limit runs out.**

![QuotaDesk panel with Codex, Claude Code and Antigravity at work](docs/assets/screens/panel-working.png)

[Project site](https://srbunnie.github.io/QuotaDesk/en/) · [Install](#install) · [Use cases](#use-cases) · [Add a tool](#add-a-tool) · [Roadmap](ROADMAP.en.md)

</div>

> **New desktop version (Tauri 2 + Rust).** The main app is now the [`apps/desktop`](apps/desktop/README.md) implementation — lighter, with 6-tab settings, 9 supported tools, Retro look, 3.5" Turing screen customization + live desktop simulator, and dedicated installers. The previous **.NET 10.0 WinForms** edition (`src/QuotaDesk`, `v0.4.0`) stays preserved in a dedicated legacy branch before deprecation.

Each AI has a room in the office and a character. It types when the AI works, thinks when it waits for you, drinks coffee or naps when idle, and looks for signal on its phone when there is no reading. Cards show the 5-hour and weekly limits, how fast you are using them, when the limit runs out at that pace, when it resets and any available **reset credits** (when provided by the account, such as Codex).

> Every image on this page uses **simulated data**.

## Install

### macOS

The universal preview package can be [built locally](apps/desktop/README.md#compilar-para-macos) for Apple Silicon and Intel with macOS 14 or later. Public distribution with Developer ID signing and notarization is pending.

### Windows

**One click, nothing to build.** Open PowerShell and paste:

```powershell
irm https://raw.githubusercontent.com/srbunnie/QuotaDesk/main/install.ps1 | iex
```

It downloads the latest portable package from [Releases](../../releases/latest), installs into `%LOCALAPPDATA%\Programs\QuotaDesk`, creates Start menu and desktop shortcuts and opens the panel — no admin rights needed.

Or pick your preferred format from [Releases](../../releases/latest):
- **Windows Installer (`.exe` NSIS):** `QuotaDesk-0.5.1-win-x64-setup.exe` — per-user install (no admin required), bundled offline WebView2 runtime and optional Start with Windows.
- **MSI Installer:** `QuotaDesk-0.5.1-win-x64.msi` — machine-wide (`perMachine`) installer.
- **Portable (`.zip`):** [`QuotaDesk-win-x64.zip`](../../releases/latest/download/QuotaDesk-win-x64.zip) — extract and run `QuotaDesk.exe`.

**Build and package from source.** Requires Node.js and Rust toolchain (`stable` + MSVC on Windows):

```powershell
cd apps/desktop
npm install
npm run dev              # run in development mode
npm run package:windows  # build standalone .exe, portable .zip, -setup.exe, .msi and SHA256SUMS.txt into dist/
```

Preferences, SQLite database and encrypted connections live in `%LOCALAPPDATA%\com.quotadesk.opensource.dev`; updating or reinstalling preserves your local data. *(The legacy .NET 10.0 edition remains accessible via `QuotaDesk.cmd` / `src/QuotaDesk` only during the transition period.)*

The executable is not digitally signed. On first run Windows may show *Windows protected your PC*: click **More info › Run anyway**.

## What it tracks

| Tool | Data | Source |
|---|---|---|
| **Codex** | 5-hour and weekly limits, reset credits (`↻ N`) and status | `codex app-server` (`account/rateLimits/read`) and local session logs |
| **Claude Code** | 5-hour and weekly limits, live status and pending requests | Claude Code statusLine, Claude app history, local hooks and optional **Anthropic API** (30d cost) |
| **Antigravity** | limits per model group and status | local `127.0.0.1` server (`--csrf_token` or `daemon/hub_*.json` / `ls_*.json` discovery on 2.34+) |
| **Magnific** (Creative card) | credit balance and usage | Magnific official MCP (`account_balance`), browser login |
| **OpenRouter** | key balance/limit and usage | OpenRouter official MCP (`get-credits` with `get-current-key` fallback), browser login |
| **Figma** | global service availability | public status page (`Figma Agent`) |
| **Cursor** | usage limit and reset | read-only local reader |
| **Kimi Code** | usage limit and reset | read-only local reader |
| **OpenCode Go** | usage limit and reset | read-only local reader |

`~` marks estimated values. Old readings show as stale, and a source that changes format shows "no signal". QuotaDesk never makes up a number.

## Use cases

**Don't hit the limit in the middle of a task.** Each card's bar has a pace marker. If you are spending faster than the window allows, the card warns you: "at this pace the limit runs out ~16:08, before it resets." When an account has **reset credits** (such as Codex), the green `↻ N` badge shows how many are available and when they expire.

![Codex 5-hour limit used up, Claude at 93% and one pending permission request](docs/assets/screens/panel-waiting.png)

**Know when an agent is waiting for you.** When a Claude Code session asks for permission or asks a question, the character starts thinking, the card shows a badge with the number of pending requests and Windows shows a notification. Click it to see the list.

**Retro look or modern Office.** Switch in **Settings › Appearance** between the modern **Office**, the classic three-desk **Retro** look or **Cards only**, plus customize fonts, border glow and scale (80% to 120%).

![Classic Retro look with three desks and original numeric cards](docs/assets/screens/panel-retro.png)

**Track prepaid credits and API spend.** For Magnific and OpenRouter (including personal non-admin keys via `get-current-key`), the card displays your balance, limit and spend; for Claude, you can also add an independent **Anthropic API** connection to track 30-day spend.

**See it at a glance, without opening anything.** The minimal edge bar (notch style, instant on/off response with no animation lag) sticks to any edge of any monitor. Hover it to open dual-ring gauges and a bubble with limits, pace, reset credits and forecast; right-click to pin, switch styles or disable. The tray icon also shows a gauge per tool.

<p align="center"><img src="docs/assets/screens/notch.png" alt="Edge bar bubble with the Claude Code limits and a forecast of when they run out" width="400"></p>

**A dedicated panel on a small screen (with desktop simulator).** A 3.5" USB-C screen (Turing Smart Screen and clones via CH340) becomes a permanent mini panel with auto-paging. You can hide characters, hide the header, choose 1, 2 or 3 providers per screen, scale typography for distance reading, and open the built-in **Turing 3.5" Simulator** right on your desktop before pushing to hardware.

<p align="center">
<img src="docs/assets/screens/mini-landscape.png" alt="480x320 mini monitor with three tools" width="460">
<img src="docs/assets/screens/mini-portrait.png" alt="320x480 mini monitor in portrait" width="205">
</p>

<p align="center"><img src="docs/assets/screens/turing-sim.png" alt="Built-in Turing 3.5-inch Simulator window on desktop showing 480x320 preview" width="480"></p>

**Keep a nice-looking office all day.** The windows show the real sky anywhere on Earth (optional, via Open-Meteo with MET Norway CC BY 4.0 fallback): sunrise, sun, clouds, rain, storms with lightning, snow and the moon in the right phase.

<p align="center">
<img src="docs/assets/screens/sky-sunset.png" alt="The office at sunset" width="32%">
<img src="docs/assets/screens/sky-storm.png" alt="The office during a storm" width="32%">
<img src="docs/assets/screens/idle-sleep.png" alt="Idle characters napping at night" width="32%">
</p>

## Set up each tool

Step-by-step instructions for each tool, including what to do when something doesn't show up, are in **[tutorials/connect-tools.md](tutorials/connect-tools.md)**. In short:

- **Codex:** just have the Codex CLI or desktop app installed and signed in. QuotaDesk looks for the executable in `AI_MONITOR_CODEX_EXE`, in `PATH` and in the app folder.
- **Claude Code:** exact limits come from `statusLine`, which runs in terminal Claude Code. Point `statusLine` in `%USERPROFILE%\.claude\settings.json` to `%LOCALAPPDATA%\com.quotadesk.opensource.dev\claude-statusline.ps1` (maintained automatically by the app) and optionally merge `hooks` for live activity. See [Connect Claude Code](https://srbunnie.github.io/QuotaDesk/en/docs/connect-claude.html).
- **Antigravity:** open Antigravity; limits show up automatically while running (including `daemon/hub_*.json` / `ls_*.json` discovery on 2.34+).
- **Magnific and OpenRouter:** use **Settings › Connections › + Add** (or the card menu) and sign in via your browser. **Switch account…** on the card clears the active login.
- **Weather (optional):** **Settings › Connections › Weather** (search your city or enter coordinates).
- **Settings (6 tabs):** General, Connections, Monitors, Appearance, Alerts and Data.

<p align="center"><img src="docs/assets/screens/settings.png" alt="QuotaDesk v0.5.1 six-tab Settings dialog" width="470"></p>

## Privacy and security

- There is no QuotaDesk telemetry, account, cloud sync, or prompt upload; the app never calls models. Usage connections query provider data only when you select **Refresh**.
- Claude/Codex subscription connections read local limits already exposed by those apps. The optional **Anthropic API** connection sends its Admin/Analytics key and requested date range directly to `https://api.anthropic.com`; it receives aggregated token/cost data, never prompts or responses. It does not read the key stored by Claude Code.
- The hook receiver only listens on `127.0.0.1:32871` and refuses requests coming from web pages. From the hook body it only uses the session id, the tool name, the notification type and the folder name; nothing is saved.
- The Antigravity session token stays in memory only and is cleared after reading. Magnific and OpenRouter logins are stored with DPAPI (only your Windows user can read them).
- Other network destinations: `https://mcp.magnific.com`, `https://mcp.openrouter.ai/mcp`, `https://status.figma.com`, `https://api.open-meteo.com`, `https://geocoding-api.open-meteo.com` and `https://api.met.no` (optional weather; receives position rounded to ~1 km).
- Tauri app connections and preferences live in `%LOCALAPPDATA%\com.quotadesk.opensource.dev` (`quotadesk.sqlite3` with DPAPI-protected credentials and `window-state.json`). No prompts or responses are ever stored.

Open **Settings › Connections › Manage** (or `+ Add`) to add connections. A provider can have independent connections: Claude subscription and Anthropic API stay on separate rows, each with its own billing mode, status, and local configuration.

Security issues: see [SECURITY.md](SECURITY.md#english).

## Add a tool

For coding agents, the full guide, with the project rules and the adapter skeleton, is in **[AGENTS.md](AGENTS.md#tutorial-adicionar-uma-ferramenta)** (in Portuguese). Codex, Cursor and others read that file on their own; Claude Code gets it through `CLAUDE.md`.

The [`skills/add-provider`](skills/add-provider/SKILL.md) skill teaches an agent (Claude Code, Codex…) to add a new tool end to end: the reader, the office room and the character with 12 poses. It includes the generation prompts, the chroma-key rules and the scripts that cut, align and validate the art:

```bash
python skills/add-provider/scripts/add_room.py --id cursor --room cursor-room.png --seat 182
python skills/add-provider/scripts/cut_poses.py --id cursor --sheet cursor-sheet.png --sheet2 cursor-sheet2.png
python skills/add-provider/scripts/validate_assets.py
```

To use it in Claude Code, copy the folder to `.claude/skills/` (or `~/.claude/skills/`) and ask "add Cursor to QuotaDesk".

## Code structure

The primary desktop app lives in `apps/desktop` (Tauri 2 + Rust in `src-tauri` and UI in `ui/`). The legacy C# .NET 10.0 WinForms edition remains temporarily in `src/QuotaDesk` while preserving its history in a legacy branch before deprecation.

| Path | Role |
|---|---|
| `apps/desktop/src-tauri/src/lib.rs`, `main.rs`, `startup.rs` | Tauri entry point, single instance, tray, edge dock, Turing simulator, preferences and lifecycle |
| `apps/desktop/src-tauri/src/{codex,claude,claude_hooks,antigravity,cursor,kimi,opencode,figma,mcp}.rs` | quota readers, hooks, local discovery and OAuth/MCP |
| `apps/desktop/src-tauri/src/{connections,profile_storage,renewals,turing}.rs` | SQLite/DPAPI store, safe profile migration, renewal alerts and USB Turing RGB565 protocol |
| `apps/desktop/ui/{index.html,loft.js,styles.css,dock.*,turing-model.js,turing-preview.*}` | voxel/retro office, minimal edge dock, 6-tab settings and Turing simulator |
| `apps/desktop/scripts/{test-windows.ps1,package-windows.ps1}` | Rust test runner and Windows packaging (`.exe`, `.zip`, `-setup.exe`, `.msi`) |
| `src/QuotaDesk` *(legacy .NET 10.0)* | original WinForms implementation kept during branch transition |

### Tests and packaging

```powershell
# Rust unit tests and JS UI model tests
powershell -ExecutionPolicy Bypass -File apps\desktop\scripts\test-windows.ps1
npm --prefix apps/desktop run test:ui

# Build standalone executable, portable ZIP and installers (NSIS + MSI) into dist/
npm --prefix apps/desktop run package:windows

# Leak and secret scan before committing
powershell -ExecutionPolicy Bypass -File scripts\scan-leaks.ps1 -All
```

## Contributing

Issues and pull requests are welcome. Before opening a PR, run the self-tests and turn on the hooks that block keys and personal data:

```powershell
git config core.hooksPath .githooks
```

Never attach `settings.json`, `*.dat` files, `error.log` or screenshots with your account data. The full rules are in [SECURITY.md](SECURITY.md#english).

## Credits and license

- **Authors:** a partnership between [@edirsooo](https://github.com/edirsooo) and [@srbunnie](https://github.com/srbunnie). Open source and free to use and customize.
- **Contributions:** [@hfabio](https://github.com/hfabio), with macOS fixes, and [@ckuf1st](https://github.com/ckuf1st), with the usage history.
- **Code:** [MIT](LICENSE) license.
- **Art:** all illustrations in the app — the office rooms, the characters and their poses — were generated with AI in Magnific.
- **Icons:** [Lucide](https://lucide.dev) (ISC), in `src/QuotaDesk/assets/lucide`.
- **Fonts:** JetBrains Mono, Roboto, Exo 2, Geist Pixel and Jersey 25, from [Google Fonts](https://fonts.google.com), under the SIL Open Font License 1.1. They live in `src/QuotaDesk/assets/fonts`, with their licenses.
- **Trademarks:** the names and logos of Claude, Codex/ChatGPT, Antigravity, Figma, Magnific and OpenRouter belong to their owners and appear only to identify each service. QuotaDesk is independent and not affiliated with any of them.

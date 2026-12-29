# Desktop generation (Tauri 2)

QuotaDesk now runs natively on Tauri 2 + Rust (`apps/desktop`), keeping the voxel office, cards and privacy of the original release while adding 7-tab settings, the Retro look, a built-in Turing 3.5" preview simulator and native Windows installers.

> **.NET 10.0 transition:** the previous WinForms (`.NET 10.0`, `v0.4.0`) edition is being preserved on a dedicated legacy branch for later deprecation. See [Install](install.md) for the new formats (`.exe`, `.zip`, `-setup.exe` and `.msi`).

## What's new

- **Simpler settings:** a gear at the top opens seven tabs, with one option per row and one main action per account.
- **Quotas for agents (Windows 0.6.0 or later):** Claude Code, Codex and T3 Code can check how much is left on each account and ask for a new reading. See [how to turn it on](agent-quotas.md).
- **Reset credits:** displays available quota resets (`↻ N resets`) and next expiry when exposed by the account (such as Codex).
- **Antigravity:** reads quotas through the official CLI on Windows.
- **Instant notch-style edge bar:** immediate on/off hover response without lag, dual-ring gauges, forecast bubble and right-click menu.
- **Customizable 3.5" Turing screen + Simulator:** hide characters or header, pick 1 to 3 providers per page, scale typography for distance readability and open the **Turing 3.5" Simulator** right on your desktop.
- **Retro look:** the classic three-desk office with the original cards.
- **Exact Claude limits** from Claude Code's official command, with no terminal open and no quota spent.

## Header

The buttons are always in sight: pending alerts, sound, lock position, always on top, refresh (`F5`), compact (`F11`), minimize to tray, settings and quit. With **Show top menu** off, the header hides and slides in when the pointer reaches the top.

## Settings

| Tab | What it has |
|---|---|
| **Accounts** (`Contas`) | state and main action of each account, refresh interval and quotas for agents |
| **Cards** (`Cartões`) | which tools appear, their order and which limits to show |
| **Appearance** (`Aparência`) | panel look, background, animations, scale, glow and fonts |
| **Window** (`Janela`) | always on top, position, start with Windows, panel size and edge bar |
| **USB screen** (`Tela USB`) | 3.5" second screen, preview on the computer and what appears on it |
| **Alerts** (`Avisos`) | sound, Claude Code pending requests and limit resets |
| **About** (`Sobre`) | version, update and diagnostics |

Each option is explained in [Settings](settings.md).

## Cards

Each card's **⋯** button opens the tool's menu:

- refresh usage;
- connect or switch account;
- how to connect;
- pending requests;
- next group or tool;
- **Detail level**: icon only, icon and status, or full data;
- **Visible windows**: 5 hours and weekly;
- hide the tool.

The bars show a pace marker: where usage would be if the limit were spent evenly until it resets.

In the **Retro** look, each card shows one big window (the dots switch between 5 hours and weekly), the other one as a thin bar, and the **RESETS IN** box with day and time.

## Weather

Online weather is paused. Office windows follow your local clock.

## Edge bar

The edge bar sits on any edge of any monitor and has two styles:

- **Minimal:** a black tab attached to the edge, inspired by Codenotch. Collapsed, it is a thin strip with two small bars per tool. Under the pointer, it opens with one ring per tool (5 hours outside, weekly inside). Over a tool, a card shows the reset, the usage, the headroom or pace, and the forecast.
- **Expanded:** the list with bars.

Right-click to keep the bar open, open the panel, switch style, center it on the edge or turn it off. To move it, drag it: it snaps to the nearest edge and remembers the spot.

## Claude subscription

Every 5 minutes, QuotaDesk asks Claude Code itself for the limits, with the official `/usage` command. It needs no open terminal and spends no quota. The status line, the T3 Code cache and the Claude app history are fallbacks. See [Connect Claude Code](connect-claude.md).

QuotaDesk does not read Claude's login and does not call the API for you.

## Privacy

The rules are the same as in the current version: no telemetry, and your data stays on your computer. Data and preferences live in `%LOCALAPPDATA%\com.quotadesk.opensource.dev`, apart from the current version. See the network destinations in [Privacy](privacy.md#network).

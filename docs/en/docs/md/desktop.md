# New version (Tauri)

The new QuotaDesk is rewritten in Tauri and is being validated on Windows. It keeps the current version's office, cards and privacy, and makes the settings simpler.

> **Being validated:** the version you can install is still the current one (WinForms). The Tauri version has no public installer yet; this page describes what it brings.

## What changes

- **Simpler settings:** a gear at the top opens six tabs, one option per row.
- **More tools:** besides the current six, it reads Cursor, Kimi Code and OpenCode Go.
- **Weather anywhere on the planet:** search by city or by coordinates, free and with no account.
- **Notch-style edge bar:** rings per tool, a card with the forecast, right-click menu and drag to any edge.
- **Retro look:** the classic three-desk office with the original cards.
- **Weather animations:** clouds, drizzle, rain, storms with lightning, snow and fog in the windows.
- **Exact Claude limits** from Claude Code's status line, with the Claude app history as a fallback.

## Header

The buttons are always in sight: pending alerts, sound, lock position, always on top, refresh (`F5`), compact (`F11`), minimize to tray, settings and quit. With **Show top menu** off, the header hides and slides in when the pointer reaches the top.

## Settings

| Tab | What it has |
|---|---|
| **General** | always on top, lock position, start with the system, show top menu, minimize to tray |
| **Connections** | turn tools on and order them, **Connect** when a connection is missing, weather and **Advanced connections** (verify, reinstall, edit, remove, API key, another account) |
| **Monitors** | resolution (Desktop or Compact), USB second screen, screen on its side, edge bar (monitor and edge) |
| **Appearance** | panel look (Office, Retro or Cards only), background, animations, edge bar style, scale from 80% to 120%, border glow and fonts |
| **Alerts** | sound on attention, Claude Code pending requests, limit resets |
| **Data** | auto refresh, refresh now and last refresh |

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

In **Settings › Connections › Weather**, search for your city by name and pick it from the list, which shows region and country to tell same-named places apart. Or type coordinates, such as `-23.55, -46.63`; they are saved without going through the search. Picking a place turns the weather on, and the temperature can be in °C or °F.

The data comes from Open-Meteo and, when it is down, from MET Norway, both free, with no account, and licensed CC BY 4.0. Only the name you type in the search and, every 30 minutes, the position rounded to about 1 km leave your computer.

## Edge bar

The edge bar sits on any edge of any monitor and has two styles:

- **Minimal:** a black tab attached to the edge, inspired by Codenotch. Collapsed, it is a thin strip with two small bars per tool. Under the pointer, it opens with one ring per tool (5 hours outside, weekly inside). Over a tool, a card shows the reset, the usage, the headroom or pace, and the forecast.
- **Expanded:** the list with bars.

Right-click to keep the bar open, open the panel, switch style, center it on the edge or turn it off. To move it, drag it: it snaps to the nearest edge and remembers the spot.

## Claude subscription

The new version reads Claude's limits from two local sources:

1. **Claude Code's status line (exact):** after each reply in the terminal, Claude Code passes the account limits to a QuotaDesk script, which saves only the 5-hour and weekly percentage and reset time. See how to turn it on in [Connect Claude Code](connect-claude.md#new-version-tauri).
2. **Claude app history:** samples about every 15 minutes, only while the app is open, with no reset time.

The most recent reading wins. QuotaDesk does not read Claude's login and does not call the API for you.

## Privacy

The rules are the same as in the current version: no telemetry, and your data stays on your computer. Data and preferences live in `%LOCALAPPDATA%\com.quotadesk.opensource.dev`, apart from the current version. See the network destinations in [Privacy](privacy.md#new-version-tauri).

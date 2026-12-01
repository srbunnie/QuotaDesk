[Português](ROADMAP.md) · **English**

# Roadmap

With **v0.5.0**, QuotaDesk completed its migration from `.NET 10.0 WinForms` to **Tauri 2 + Rust** (`apps/desktop`), keeping the voxel office, quota cards, strict local privacy and tool connectors while decoupling the core from Windows-only GUI code. The previous `.NET 10.0` edition is preserved on the [`legacy/winforms-net10`](https://github.com/srbunnie/QuotaDesk/tree/legacy/winforms-net10) branch and no longer receives new features.

The focus now is refining everyday Windows usability and shipping native builds for **Linux** and **macOS**.

## Platform status

| Piece | Windows (v0.5.0 shipped) | Linux (planned) | macOS (planned) |
|---|---|---|---|
| Desktop app | Tauri 2 + WebView2 (`apps/desktop`) | Tauri 2 + WebKitGTK | Tauri 2 + WKWebView |
| Status icon | Dynamic native tray | StatusNotifierItem tray | Menu bar icon |
| Edge bar | Instant (On/Off) per edge & monitor | X11 / Wayland overlay | Floating monitor edge bar |
| Credentials & DB | SQLite + local DPAPI | SQLite + Secret Service (`libsecret`) | SQLite + Keychain |
| Data folder | `%LOCALAPPDATA%\com.quotadesk.opensource.dev` | `~/.local/share/com.quotadesk.opensource.dev` | `~/Library/Application Support/com.quotadesk.opensource.dev` |
| Notifications | Native Windows notifications (`WinRT`) | `libnotify` / `notify-rust` | Notification Center |
| Claude Code statusLine | `claude-statusline.ps1` | `sh` script | `sh` script |
| Install | `.exe` (NSIS), `.msi`, portable `.zip` & `install.ps1` | `.AppImage` and `.deb` | Signed & notarized `.dmg` |

## Next milestones

### 1. Tauri UI polish & full localization
- **English UI switcher:** bring back the full `PT / EN` interface selector inside the Tauri UI (`apps/desktop/ui`) and Settings modal.
- **Compact layout refinements:** tighten badge spacing (`↻ N resets`, pending counters) across narrow card widths.

### 2. Linux & macOS builds
- **Linux:** validate Tauri packaging and edge bar behavior on GNOME/KDE (X11 & Wayland), build `.AppImage` and `.deb`, integrate `libsecret` credential protection and a POSIX `sh` `statusLine` helper.
- **macOS:** integrate Keychain secret storage, menu bar tray UX and signed/notarized universal `.dmg` (Apple Silicon + Intel).
- **Cross-platform CI:** run `cargo test` and `npm run test:ui` on Windows, Linux and macOS on every PR.

### 3. Providers & connections
- **One-click Claude Code setup inside the app:** write/verify `statusLine` and `hooks` in `%USERPROFILE%\.claude\settings.json` with automatic backup, avoiding stale script paths after upgrades.
- **Cursor, Kimi Code & OpenCode Go:** finalize end-to-end live telemetry coverage across all three connectors.
- **OpenRouter & Magnific:** proactive warning before the 7-day OAuth authorization expires, plus fast workspace/personal key switching directly from the card.
- **Anthropic API:** visual 30-day cumulative cost breakdown and monthly spend projection alongside subscription quota cards.

### 4. 3.5" USB screen (Turing) & local analytics
- **More rotation options & power saving:** selectable 90° clockwise/counter-clockwise landscape orientation and frame-send pause when the workstation is locked.
- **Non-Windows serial permissions:** document and test `udev` rules on Linux and USB serial access on macOS.
- **Local history view:** weekly trend charts and cross-provider comparisons backed strictly by the local `quotadesk.sqlite3` database.

## How to help

- Open an [issue](https://github.com/srbunnie/QuotaDesk/issues) with your OS, desktop environment or 3.5" USB screen hardware so we can prioritize testing.
- Follow the privacy and security rules in [SECURITY.md](SECURITY.md#english) and the development guide in [docs/en/docs/md/develop.md](docs/en/docs/md/develop.md).
- To add a new AI tool, use the [`skills/add-provider`](skills/add-provider/SKILL.md) skill and read [AGENTS.md](AGENTS.md#tutorial-adicionar-uma-ferramenta).

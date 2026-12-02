[Português](ROADMAP.md) · **English**

# Roadmap

With **v0.5.0**, QuotaDesk completed its migration from `.NET 10.0 WinForms` to **Tauri 2 + Rust** (`apps/desktop`), keeping the voxel office, quota cards, strict local privacy and tool connectors while decoupling the core from Windows-only GUI code. The previous `.NET 10.0` edition is preserved on the [`legacy/winforms-net10`](https://github.com/srbunnie/QuotaDesk/tree/legacy/winforms-net10) branch and no longer receives new features.

The focus now is refining everyday Windows usability and shipping native builds for **Linux** (Ubuntu Desktop first) and **macOS** (experimental, without a paid signing certificate).

## Platform status

| Piece | Windows (v0.5.1 released) | Linux (planned) | macOS (planned) |
|---|---|---|---|
| Desktop app | Tauri 2 + WebView2 (`apps/desktop`) | Tauri 2 + WebKitGTK | Tauri 2 + WKWebView |
| Status icon | Dynamic native tray | StatusNotifierItem tray | Menu bar icon |
| Edge bar | Instant (On/Off) per edge & monitor | X11 / Wayland overlay | Floating monitor edge bar |
| Credentials & DB | SQLite + local DPAPI | SQLite + Secret Service (`libsecret`) | SQLite + Keychain |
| Data folder | `%LOCALAPPDATA%\com.quotadesk.opensource.dev` | `~/.local/share/com.quotadesk.opensource.dev` | `~/Library/Application Support/com.quotadesk.opensource.dev` |
| Notifications | Native Windows notifications (`WinRT`) | `libnotify` / `notify-rust` | Notification Center |
| Claude Code statusLine | `claude-statusline.ps1` | `sh` script | `sh` script |
| Install | `.exe` (NSIS), `.msi`, portable `.zip` & `install.ps1` | `.deb` (primary) and `.AppImage` | Ad-hoc signed `.dmg` (experimental) and build from source |

## Next milestones

### 1. Tauri UI polish & full localization
- **English UI switcher:** bring back the full `PT / EN` interface selector inside the Tauri UI (`apps/desktop/ui`) and Settings modal.
- **Compact layout refinements:** tighten badge spacing (`↻ N resets`, pending counters) across narrow card widths.

### 2. Linux & macOS builds

The order is: **stable Windows → Linux (Ubuntu Desktop) → experimental macOS.** Each phase starts only when the previous one has green CI and an executed manual test checklist.

**Phase 0 — Stable Windows (in progress)**
- Fix the findings of the security and stability review (allowed hosts for Kimi/Cursor, `RefreshGate` on every reader, background lifecycle, new providers wired into the UI).
- Pull-request CI (`ci.yml`) and a `release.yml` that creates the release **as a draft only**: publishing stays manual.

**Phase 1 — Linux, Ubuntu Desktop (22.04, 24.04 and newer)**
- **Packages:** `.deb` as the primary format and `.AppImage` as an alternative (needs `libfuse2`; to be documented). Built on the `ubuntu-22.04` runner to keep glibc compatibility.
- **Why not Flatpak or Snap for now:** the app reads credentials of other tools from `~/.codex`, `~/.claude` and `~/.kimi`, and those formats' sandboxing needs broad home access (or classic confinement for Snap). Revisit later.
- **Code:** `libsecret` through `secret-tool` (already sketched in `credential_store.rs`), an Antigravity reader that does not use `powershell.exe`, a `sh` `statusLine`, and a `libayatana-appindicator3-1` dependency in the `.deb`.
- **Wayland:** it is Ubuntu's default session and does not let an app position its own window or keep it always on top; the edge bar and the panel position next to the tray need real testing.
- **Turing screen:** `dialout` group and a `udev` rule (Ubuntu's `brltty` tends to grab CH340 adapters).
- **Developing on Windows:** `apps/desktop/scripts/linux-dev.ps1` uses Docker Desktop (real Linux through WSL2) to build, test, produce the `.deb`/`.AppImage` and check `apt install` on clean Ubuntu 22.04 and 24.04. It has no desktop: tray, Wayland and the edge bar need an Ubuntu Desktop VM.
- **Later:** a signed apt repository of our own, so Ubuntu's Software Updater delivers updates.

**Phase 2 — macOS, experimental and without a paid certificate**
- Without the Apple Developer Program there is no notarization: Gatekeeper blocks a `.dmg` downloaded in a browser. The app only runs on Apple Silicon with an ad-hoc signature (`"signingIdentity": "-"`), which is free.
- **Channels:** (1) build from source, with a script and a Homebrew formula in our own tap (what is compiled on the machine is not quarantined); (2) an ad-hoc `.dmg` built in CI, with SHA-256, attestation and "Open Anyway" instructions. Do not try the official Homebrew cask (confirm the current Gatekeeper rule first).
- **Code:** Keychain through the native API (`security-framework`) instead of `security -w` (the secret shows up on the command line), menu bar and edge bar.
- **Testing:** on the Mac Mini, including downloading the `.dmg` in a browser from a pre-release to see the real Gatekeeper experience. Ship arm64 only at first; Intel only if there is demand and a tester.
- **Later:** reconsider the Apple Developer Program if there is real demand.

**Cross-platform CI**
- `cargo test` and `npm run test:ui` on Windows, Linux and macOS on every PR. Since not all three systems will be at hand, CI catches a forgotten `cfg(windows)` before merge.
- Only Windows and Linux go into the stable release; macOS ships as a `prerelease`.

**Updates**
- **New-version notice (simple variant):** the app queries `releases/latest` on GitHub (from the Rust backend, keeping the CSP closed), compares versions with SemVer, ignores drafts and pre-releases, caches the result for 1 hour and can be turned off in Settings. It shows a header icon and opens the release page. It never downloads or runs installers.
- **Automatic update:** only with `tauri-plugin-updater` and an Ed25519 signature (key kept outside the repository). It applies to NSIS, AppImage and the macOS `.app`. Installs through `.deb` or a package manager only show the notice.
- **Release policy:** approved PR with green CI → merge into `main` → tag `vX.Y.Z` created only on a `main` commit → `release.yml` creates the draft → manual publish.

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

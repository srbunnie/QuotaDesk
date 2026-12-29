# Install

Install **QuotaDesk 0.6.0 for Windows** using the installer, the portable `.zip` package or PowerShell. Version 0.6.0 includes [quotas for agents](agent-quotas.md) and on-demand MCP refresh.

## Install options (Windows 10/11)

- **Windows Installer (`QuotaDesk-0.6.0-win-x64-setup.exe`):** [download the NSIS installer](https://github.com/srbunnie/QuotaDesk/releases/download/v0.6.0/QuotaDesk-0.6.0-win-x64-setup.exe) and run it. Installs per user (no admin needed), bundles the offline WebView2 runtime and registers clean uninstall.
- **MSI Installer (`QuotaDesk-0.6.0-win-x64.msi`):** [download the MSI package](https://github.com/srbunnie/QuotaDesk/releases/download/v0.6.0/QuotaDesk-0.6.0-win-x64.msi) for machine-wide installation, also with offline WebView2 bundled.
- **Portable (`.zip`):** download [`QuotaDesk-0.6.0-win-x64.zip`](https://github.com/srbunnie/QuotaDesk/releases/download/v0.6.0/QuotaDesk-0.6.0-win-x64.zip), extract and run `QuotaDesk.exe`. Keep `quotadesk-cli.exe` in the same folder: it is what agents use to [check the quotas](agent-quotas.md).

## One-click install (PowerShell)

Open PowerShell and paste:

```powershell
irm https://raw.githubusercontent.com/srbunnie/QuotaDesk/main/install.ps1 | iex
```

The script:

1. downloads [`QuotaDesk-win-x64.zip`](https://github.com/srbunnie/QuotaDesk/releases/latest/download/QuotaDesk-win-x64.zip) from [Releases](https://github.com/srbunnie/QuotaDesk/releases/latest);
2. installs into `%LOCALAPPDATA%\Programs\QuotaDesk`;
3. adds Start menu and desktop shortcuts;
4. opens the panel.

## Build and package from the repository

Requires Node.js and Rust (`stable` + MSVC tools on Windows):

```powershell
git clone https://github.com/srbunnie/QuotaDesk.git
cd QuotaDesk/apps/desktop
npm install
npm run dev              # run locally in dev mode
npm run package:windows  # build .exe, portable .zip, -setup.exe, .msi and SHA256SUMS.txt into dist/
```

> **Legacy edition (.NET 10.0 WinForms):** the previous release (`0.4.0`, under `src/QuotaDesk` / `QuotaDesk.cmd`) is moving to a dedicated legacy branch for gradual deprecation and no longer receives new features.

## Update

Run the new installer (NSIS/MSI) or run the PowerShell command again. Preferences, the SQLite database (`quotadesk.sqlite3`) and DPAPI-protected connections stay in `%LOCALAPPDATA%\com.quotadesk.opensource.dev` across updates.

The regular installer says that another version is already there. Keep **Do not uninstall** selected: **Start with Windows** stays on, and the agents using `quotadesk-cli.exe` are not interrupted. The PowerShell command does not interrupt them either. Close `quotadesk-cli.exe` before using the MSI or the ZIP.

## "Windows protected your PC"

The executable is not digitally signed. On first run Windows may show *Windows protected your PC*: click **More info › Run anyway**.

## Start with Windows

Turn on **Settings › Window › Start with Windows** (`Janela › Iniciar com o Windows`), available in the packaged Windows version. It writes only to the current user `HKCU` registry and is cleaned up on uninstall.

## Uninstall

- **Installed via NSIS / MSI:** turn off **Start with Windows**, close QuotaDesk and remove **QuotaDesk** in Windows *Settings › Apps*.
- **Portable / PowerShell:** close the app and delete `%LOCALAPPDATA%\Programs\QuotaDesk` and the shortcuts.
- To also delete preferences, connections and history, remove `%LOCALAPPDATA%\com.quotadesk.opensource.dev` (and revoke Magnific / OpenRouter access on each service site if desired).

## Next step

[Connect your first tool](connect-codex.md). Codex, Claude Code, Antigravity and Figma work on their own if you are already signed in to them. OpenRouter asks for one sign-in in the browser.

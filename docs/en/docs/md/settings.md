# Settings

What each option in QuotaDesk's six settings tabs does: **General**, **Connections**, **Monitors**, **Appearance**, **Alerts** and **About**.

Open them via the gear button at the top of the panel.

![QuotaDesk v0.5.0 Settings window showing the six tabs: General, Connections, Monitors, Appearance, Alerts and About (Portuguese UI)](https://srbunnie.github.io/QuotaDesk/assets/screens/settings.png)

## General

| Option | What it does |
|---|---|
| **Always on top** (`Sempre no topo`) | Keeps the panel above other windows. |
| **Lock position** (`Fixar a posição`) | Prevents dragging the panel accidentally. |
| **Start with system** (`Iniciar com o sistema`) | Launches QuotaDesk when you sign in to Windows (available in packaged builds). |
| **Show top menu** (`Exibir menu superior`) | Keeps the top button bar visible; when off, it folds into a thin strip and reveals on hover. |
| **Minimize to tray** (`Minimizar para a bandeja`) | Hides the panel while keeping monitoring active in the tray icon. |
| **Auto refresh** (`Atualização automática`) | **15 seconds**, **30 seconds** or **60 seconds**. |
| **Refresh now** (`Atualizar agora`) | Polls every enabled tool immediately (`F5`) and shows when the last reading happened. |

## Connections (`Conexões`)

- **Tool list:** toggle any AI tool on/off and **drag the handle** to reorder rooms and cards.
- **Consumption and updates on each connection:** **Check consumption** (`Verificar consumo`) re-reads the source and shows the values it returned, flagging when the sample is stale; **Refresh reading** (`Atualizar leitura`, subscriptions) asks the source for a fresh reading; **Update installation** (`Atualizar instalação`) opens the official instructions to update Codex, Claude Code, Antigravity or OpenCode. Claude also has **Configure status line** and **Use T3 Code limits** (see [Connect Claude Code](connect-claude.md)).
- **Add provider / connection:** click **`+ Adicionar`** to connect an account (OAuth or DPAPI-protected API key) or **Gerenciar** to verify, edit, enable/disable or remove advanced connections. See also [Add a provider](add-provider.md).
- **Weather (`Clima`):**
  - **Real weather in the window:** when on, windows show live clouds, drizzle, rain, storms, snow, fog and sun/moon phases; when off, sky follows your local clock.
  - **Location & unit (°C / °F):** search any city by name or enter coordinates (`-23.55, -46.63`). Free data from **Open-Meteo** with **MET Norway** fallback (CC BY 4.0), zero telemetry.

## Monitors (`Monitores`)

| Option | What it does |
|---|---|
| **Resolution** (`Resolução`) | **Desktop** or **Compact**. `F11` also switches. |
| **Second screen (mini monitor)** | Enables the 3.5" USB screen (Turing Smart Screen and compatible models). See [Mini monitor](use.md#mini-monitor). |
| **USB screen status** | Displays *Connected on COMx*, *Found on COMx · off* or *No USB screen found*. |
| **USB screen on its side** | Renders the 480×320 horizontal layout and rotates 90° for the physical display. |
| **Scan again** (`Procurar`) | Rescans serial ports. Close the manufacturer's software first. |
| **Simulate screen on desktop** (`Abrir prévia`) | Opens the built-in **Turing 3.5" Simulator** window with `1×`, `1.5×`, `2×` zoom and page controls. |
| **Providers per screen** | **1 per screen (distance)**, **2 per screen** or **3 per screen (default)**. |
| **Show characters on Turing** | Turning this off dedicates the full screen to larger bars and percentages. |
| **Information size** | **Normal**, **Large** or **Extra large** typography for distance reading. |
| **Show header on Turing** | Shows logo, clock, weather icon/temperature and overall freshness LED at the top. |
| **Page switch interval** | Auto-pages every 5, 8, 12 or 20 seconds, or stays fixed on page 1. |
| **Providers shown on Turing** | Pick any subset of providers to display on the secondary screen. |
| **Edge bar** (`Barra lateral`) | Turns on the edge bar attached to the chosen monitor (**Left**, **Right**, **Top** or **Bottom**). |

## Appearance (`Aparência`)

| Option | What it does |
|---|---|
| **Panel look** (`Visual do painel`) | **Office** (animated voxel loft), **Retro** (classic three-desk plate + retro cards) or **Cards only**. |
| **Background** (`Plano de fundo`) | **Local time sky** or permanent **Night**. |
| **Persona / monitor animation** | Toggle character and in-room screen animations independently. |
| **Quotas & costs** | Toggle global **5-hour**, **weekly** and **Credits + API Cost** display (OpenRouter, Magnific & Anthropic API). |
| **Edge bar style** | **Minimal** (instant on/off notch pill with dual rings and bubble) or **Expanded**. |
| **Pin the edge bar** | When off, collapses into a thin strip and opens instantly on hover. |
| **Scale** | 80%, 90%, **100% (default)**, 110% or 120%. |
| **Border glow** | **None**, **Soft** or **Normal**. |
| **Text / title fonts** | **Roboto** or **JetBrains Mono** for body text; **Exo 2**, **Roboto** or **JetBrains Mono** for headings and numbers. |

## Alerts (`Avisos`)

| Option | What it does |
|---|---|
| **Sound on attention** | Plays a subtle chime when an AI needs input or permission. |
| **Notify pending requests** | Sends a Windows notification when Claude Code is waiting for you. |
| **Notify quota resets** | Sends a notification when an exhausted quota window resets. |

## About (`Sobre`)

| Option | What it does |
|---|---|
| **Installed version** | Shows the version, platform and build date and time (UTC), for example *Version 0.5.1 · Windows x64 · built 12/03/2026, 18:37:00 UTC*. |
| **Check for QuotaDesk updates** (`Verificar atualização do QuotaDesk`) | Asks GitHub for the latest public release (only when you click) and offers the download link when a newer version exists. |

## Where preferences live

Preferences, DPAPI-encrypted connections and window state live in **`%LOCALAPPDATA%\com.quotadesk.opensource.dev`** (`quotadesk.sqlite3` and `window-state.json`). Upgrading or reinstalling QuotaDesk preserves your local data. Never attach these files to issues or PRs.

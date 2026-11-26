# QuotaDesk Cross-Platform Refactor Proposal

**Status:** Phase 1 implementation in progress. The initial Tauri MVP and local data-isolation changes are implemented and build on Windows; macOS/Linux and physical Turing validation remain open.
**Date:** 2026-11-25
**Suggested future branch:** `feature/cross-platform-desktop`

## Goal

Plan a staged path for QuotaDesk to run on Windows, macOS, and Linux while preserving its local-first behavior, provider setup, and current Windows experience during the transition. This document records research and decisions to validate; it is not an implementation checklist to execute now.

The usage dashboard remains deferred. The proposed architecture should leave room for a future dashboard of cost, tokens, and provider limits, but dashboard work is outside this port's initial scope.

## Architecture recommendation

QuotaDesk needs a desktop UI and platform-service refactor for macOS and Linux. Its current WinForms shell and Windows APIs prevent simply retargeting the existing application. The provider and quota domain does not need a full rewrite: first isolate platform-neutral models, provider contracts, and local persistence, then attach platform-specific services and a cross-platform desktop shell.

The leading options to evaluate are **Tauri 2 and Avalonia**. Tauri is a strong candidate for a consistent web-based UI and agent-friendly frontend workflow; Avalonia remains the lower-memory measured alternative on this Windows MVP. Do not decide from framework reputation: compare both with the actual voxel Loft, local provider workflows, per-platform tray behavior, and the small-screen workload before choosing. Keep the current WinForms app available as the Windows reference and fallback until the new shell reaches agreed parity. The .NET 10 SDK installed for Phase 1 is only a local build tool; it does not lock the production app to .NET.

### Framework options and decision rule

| Option | From-scratch advantages | Main cost/risk | Fit |
| --- | --- | --- | --- |
| **C# + Avalonia** | One coherent C#/XAML application stack and lowest measured private memory/working set in the current Windows MVP comparison. | Linux Wayland native backend is opt-in and documented as early; Linux tray support depends on desktop protocols. Cross-platform tray, displays and voxel custom rendering still need target-OS validation. | Strong resource baseline and alternative if native UI and serial integrations are easier to stabilize in .NET. [.NET 10 is active LTS through 2028-11-14](https://dotnet.microsoft.com/en-us/platform/support/policy); [Avalonia support tiers and targets](https://docs.avaloniaui.net/docs/supported-platforms). |
| **Tauri 2 + Rust + TypeScript/HTML/CSS** | Browser UI stack offers straightforward agent editing and direct control over a web-oriented visual system; Rust can own local services and serial transport. | Two languages and a frontend/backend bridge need explicit contracts. Windows/macOS/Linux use different system webviews; Linux packaging needs WebKitGTK and may need appindicator for tray. Current working set was above Avalonia in the Windows MVP measurement. | **Current first candidate for the next spike**, pending target-OS verification and a real voxel/serial benchmark. Tauri uses WebView2 on Windows, WKWebView on macOS, and WebKitGTK on Linux; [Linux packaging dependencies](https://v2.tauri.app/distribute/debian/). [Codenotch's Windows port](https://github.com/vinzdg/codenotch/blob/main/windows/README.md) is another Tauri reference, not proof of identical support on every desktop. |
| **Electron + TypeScript** | Single-language UI/app logic in a very familiar frontend ecosystem; agents can edit shared web code easily. | Bundled Chromium/Node increases package size and resource footprint compared with system-webview Tauri. | Retain only if access to the full Node/Chromium ecosystem is more useful than Tauri's smaller distribution and Rust-controlled local core. [T3 Code demonstrates cross-platform packaging with Electron](https://github.com/pingdotgg/t3code/blob/main/apps/desktop/src/main.ts), but its local server, remote clients, RPC contracts, and orchestration are unnecessary for a private single-machine QuotaDesk. [Electron embeds Chromium and Node.js](https://www.electronjs.org/docs/latest). |

**Decision rule:** start the next compatibility pass with Tauri, since the maintainer values its web UI and agent-editing workflow and considers the measured resource range acceptable. Keep Avalonia as the side-by-side baseline because it used less memory in the Windows MVP. Decide after testing the actual Loft rendering, serial hardware, data isolation, tray behavior, and clean-install experience on all three systems. Keep the screen protocol and local storage contracts independent of the UI toolkit.

### Performance and Turing 3.5-inch display requirements

- QuotaDesk is a secondary utility. Compare Release builds on the same machine and fixed workload before selecting a UI/runtime: cold startup, warmed idle working set and CPU over 10 minutes, provider refresh, visible Loft animation, and Turing voxel-screen updates. Repeat runs and record OS/build/runtime settings.
- The maintainer considers the measured resource range so far low enough that RAM/CPU are quality goals but not a strict rejection threshold. Revisit if native target-system tests or the real Loft workload show meaningful impact. Framework branding or package size alone cannot predict idle CPU or actual working set.
- Keep the existing Windows app as the initial baseline. An Electron prototype is acceptable only if its measured idle and active resource use fits the agreed budget without degrading Turing updates or the main monitor.
- Treat the Turing 3.5-inch USB serial screen as a required compatibility target for the existing voxel desktops/Loft scene only. The future cost/tokens/limits dashboard belongs in the main app and must not be rendered on this screen. Preserve its 320×480 RGB565 frame protocol and dirty-region behavior behind a display renderer/transport boundary. The current Windows implementation renders the voxel scene with GDI+ and discovers the CH340 device through Registry; macOS/Linux need their own serial-port discovery, permissions, and transport adapters.
- The small screen has a slow serial link. Keep frame composition off the UI thread, serialize writes, avoid repaint loops when content is unchanged, and retain partial-frame updates. Measure refresh latency and CPU during transfer on the actual hardware.

### Research findings

| Project | Observed approach | What QuotaDesk can take from it |
| --- | --- | --- |
| [Codenotch](https://github.com/vinzdg/codenotch) | The repository describes a native macOS app and a separate Windows port built with Rust/Tauri 2. The Windows port shares design and provider concepts, but is a separate platform implementation. This is evidence of deliberate porting, not a single unchanged app running everywhere. The public project description reviewed here does not establish Linux support. | Keep provider semantics consistent across shells, and isolate platform UI/services. Maintaining multiple shells can work, but carries UI duplication and parity cost. |
| [T3 Code](https://github.com/pingdotgg/t3code) | Its installation guide lists desktop distribution for Windows, macOS, and Linux. Its architecture separates server ownership, client runtime, contracts, and provider adapters; its desktop client bundles a local server. | Separate provider adapters from orchestration and UI, define explicit ownership boundaries, and package/test each OS deliberately. QuotaDesk should adopt the separation patterns only; it does not need T3 Code's remote clients, authenticated RPC, or server architecture. |

The [T3 Code architecture notes](https://github.com/pingdotgg/t3code/blob/main/docs/internals/01_architecture.md) put provider-specific behavior behind adapters and treat capabilities as contracts. For QuotaDesk, a provider should expose supported account/billing modes and status capabilities rather than assuming that a provider name maps to one plan type. One provider may have subscription and token-billed connections at the same time.

The [Codenotch README](https://github.com/vinzdg/codenotch) also distinguishes provider source/fidelity. QuotaDesk can use a similar explicit status such as official API, local app data, or manual entry, so users can understand what a connection can report. Do not copy credentials from other applications' stores as an implicit setup shortcut.

### Framework and platform constraints

- The existing application targets Windows Forms and uses Windows-specific APIs. Microsoft documents Windows Forms as Windows-only in its [.NET porting overview](https://learn.microsoft.com/en-us/dotnet/core/porting/framework-overview).
- `System.Drawing.Common` is unsupported on non-Windows platforms in modern .NET; custom drawing must move to Avalonia drawing/Skia or another supported graphics layer ([Microsoft compatibility note](https://learn.microsoft.com/en-us/dotnet/core/compatibility/core-libraries/7.0/system-drawing)).
- Windows DPAPI-backed `ProtectedData` is Windows-specific ([API platform support](https://learn.microsoft.com/en-us/dotnet/api/system.security.cryptography.protecteddata)). Credentials need an OS vault adapter, with no silent plaintext fallback.
- Avalonia lists Windows, macOS, and Linux support, with Linux display-system and distribution considerations ([supported platforms](https://docs.avaloniaui.net/docs/supported-platforms)). Its tray support has OS/desktop-environment constraints ([TrayIcon documentation](https://docs.avaloniaui.net/controls/navigation/trayicon/)); tray behavior must be tested and must have an in-app fallback.
- .NET MAUI is not a Linux desktop target in its supported platform list ([.NET MAUI platforms](https://learn.microsoft.com/en-us/dotnet/maui/supported-platforms?view=net-maui-10.0)), so it is not the leading candidate for a three-OS desktop app.

## Product and privacy constraints

- All provider configuration, credentials, cached results, and settings remain on the user's machine. No telemetry, cloud sync, remote account, or usage-data upload is part of this proposal.
- Network access may be used only when the user configures a provider that requires an official provider API. The app should make that connection visible and should not send QuotaDesk telemetry.
- Store secrets with the operating system's secure credential facility. If a supported OS does not have a usable secure vault, do not quietly save secrets as plaintext; explain the limitation and require a deliberate alternative design decision.
- Do not scrape private credential stores or copy authentication material from Codex, Claude, or other apps. Local provider discovery may identify executable paths/configuration with clear user consent, but must not exfiltrate or expose secrets.
- Existing Windows behavior remains available while the new shell is evaluated. No destructive data migration; preserve backups and versioned local-store migrations.
- No publishing, release upload, or push to `main`/`master` is included.

## Proposed target structure

Names are provisional and should be reconciled with the repository before implementation.

```text
src/
  QuotaDesk.Core/                 # domain models, provider contracts, local store
  QuotaDesk.Platform.Abstractions/ # paths, secrets, process, startup, displays
  QuotaDesk.Platform.Windows/      # current Windows integrations behind interfaces
  QuotaDesk.Platform.MacOS/        # macOS paths, keychain, startup, display/tray
  QuotaDesk.Platform.Linux/        # Linux paths, secret service, startup, display/tray
  QuotaDesk.Desktop/               # proposed Avalonia UI
  QuotaDesk/                       # current WinForms app retained during migration
```

Avoid splitting projects solely to match this sketch. Create boundaries where they prevent platform APIs leaking into domain and provider logic.

## Roadmap and phase gates

Phases 2–7 remain proposed and not started. Each implementation phase should receive its own reviewable plan when the prior phase's exit criteria pass.

### Phase 0 — Agree on supported behavior and create an isolated branch

**Purpose:** Set a testable definition of “works on Mac and Linux” before changing architecture.

**Decisions to record:**

- Minimum macOS version and CPU architectures (Apple Silicon first; decide whether Intel is required).
- Linux release targets and architectures. Start with a defined Ubuntu LTS baseline and X11/Wayland matrix; add other distributions only with a support policy.
- Which current surfaces are essential: main monitor, launcher, settings, provider management, startup, tray/minimize behavior, and animated notch/dock. The Turing 3.5-inch USB serial display is a required compatibility target.
- Tray is optional on some Linux desktop environments; define the in-app/window fallback behavior.
- Confirm the supported provider connections and their fidelity per operating system.

**Branch handling:** `feature/cross-platform-desktop` was created on 2026-11-25 from the current `feature/provider-usage-dashboards-plan` checkout. The checkout already contained uncommitted provider work, and those changes were preserved rather than discarded or silently moved. This means the branch is not based on a clean upstream commit; before implementation work is merged or shared, the maintainer should decide whether to keep this combined base or later isolate the cross-platform work from a clean baseline.

**Exit criteria:** OS/version/architecture matrix, required feature list, privacy rules, and branch base are recorded. No code changes are part of this phase's present proposal.

### Phase 1 — Inventory, compatibility spike, and migration design

**Purpose:** Find platform dependencies and verify the UI framework choice before committing to a port.

**Work proposed:**

1. Inventory WinForms, `System.Drawing`, P/Invoke, Registry, DPAPI, Windows special folders, WMI/CIM, process launch, display enumeration, notifications, startup registration, USB/serial display support, packaging, and scripts.
2. Classify each dependency as domain, platform service, provider adapter, or UI/rendering.
3. Build a disposable Avalonia spike for a window, settings page, provider list, DPI/scaling, tray where available, and one custom-drawn surface on Windows/macOS/Linux.
4. Check the existing SQLite package and native dependencies on selected OS/RID combinations.
5. Measure the current Windows Release app as the resource baseline, then compare matching Avalonia/Tauri/Electron prototype workflows for startup, idle RAM/CPU, refresh, animation, and Turing serial updates. Define numeric budgets from those results and the maintainer's acceptance.
6. Create a feature parity matrix, including graceful “unsupported on this OS” states and Turing screen support per OS.

**Exit criteria:** A documented dependency map, a framework decision backed by a running spike on target systems and resource measurements, an agreed RAM/CPU budget, a Turing screen support approach, and an estimate for essential versus optional surfaces. If Avalonia misses a required platform constraint, compare a separate Tauri shell before choosing another route. Electron remains eligible only if its measurement meets the agreed budget.

#### Phase 1 progress — 2026-11-25

**State: partially complete.** Repository inventory, Windows-hosted build checks, and a three-run-per-mode Windows resource comparison are complete. Native execution on macOS and Linux remains required before the framework choice can be finalized. Provider-management and dashboard visual polish remain outside this cross-platform phase; framework interfaces are functional MVPs, and visual quality will be refined only for the final approved version.


**Current implementation progress - 2026-11-25:**

- The Windows development/homolog data script no longer copies files from personal data. Existing homolog files are left untouched unless the user explicitly runs `-FreshData`; that option cleans only the homolog folder and retains its own `*.dat` logins.
- The Windows app's Claude status-line cache now follows its selected `AppPaths.DataDirectory`, so isolated `dev`/`homolog` processes do not read or write the installed app's cache.
- The Tauri MVP uses the distinct `com.quotadesk.opensource.dev` identifier and initializes a local `quotadesk.sqlite3` in Tauri's app-data directory. Its database contains only schema/profile metadata and is independent from the installed QuotaDesk data and repository folder.
- The Tauri-only UI uses the real `voxel-loft.png`, `manifest.json`, room positions, and provider pose art. It navigates six rooms as two three-room views and uses slow illustrative animation. It contains no provider login, API call, dashboard data, telemetry, or serial/Turing output.
- Local Tauri Release bundling succeeded on Windows, producing an installer package. A local startup check confirmed creation of the database in `%APPDATA%\\com.quotadesk.opensource.dev`. macOS/Linux runtime, package dependencies, and physical Turing hardware remain unvalidated.
**Confirmed in the repository:**

- `AIUsageMonitor.csproj` is a `WinExe` targeting `net10.0-windows` with WinForms enabled. The existing app cannot be retargeted to macOS/Linux without replacing or separating the UI host.
- A source scan found WinForms references in 17 C# files and `System.Drawing` in 29 C# files. These are concentrated in the launcher, settings, monitor, tray, office/animation, notch/dock, mini-screen, and the new usage-dashboard forms. Dashboard UI remains deferred from the cross-platform initial scope.
- Platform calls include `user32.dll`, `gdi32.dll`, `dwmapi.dll`, Windows Registry, `SystemEvents`, Windows special folders, DPAPI (`ProtectedData`), Windows PowerShell/WMI process discovery, `cmd.exe` startup, and USB device enumeration via Registry. These must be classified behind adapters or replaced; they cannot live in portable domain code.
- Provider portability differs: the Anthropic API source is HTTP-based; Codex session data under `.codex/sessions` is path-oriented but executable discovery is Windows-specific; Claude subscription status-line setup currently ships a PowerShell script; Antigravity discovery depends on PowerShell/CIM and Windows process/network APIs. Support must be stated per connection and per OS.
- Turing screen details from the current implementation: 320×480 RGB565 over a CH340 serial link at 115200 baud; a full frame is about 307 KB and the existing measured link rate is about 165 KB/s. The current composition checks for changed 16-pixel tiles every 125 ms, sends changed rectangles, falls back to a full frame when changes exceed 60%, and rotates provider pages every 8 seconds. The protocol and dirty-region logic are portable concepts; GDI+ frame rendering and Registry-based VID/PID discovery are Windows-bound.
- `Microsoft.Data.Sqlite` resolves to `SQLitePCLRaw` native libraries for `linux-x64` and `osx-arm64` in the restored dependency graph. This is encouraging for those candidate RIDs, but does not yet prove packaging or runtime behavior on the target OS.

**Spike created:** [`spikes/avalonia-compatibility`](../../../spikes/avalonia-compatibility/README.md) is an isolated .NET 10 / Avalonia 12.2 prototype. It contains a settings/provider view with separate subscription and token-billed Claude connections, a custom-drawn usage bar, and an Avalonia system-tray menu. It is not connected to production provider code or data.

**Local validation performed:**

- Installed .NET SDK 10.0.404 under the current user's local QuotaDesk tooling directory because the machine had .NET runtimes but no SDK. The installer and SDK were not added to the repository or persistent PATH.
- The Avalonia spike built successfully for Windows `win-x64` (`Release`). Cross-target `publish` succeeded for `linux-x64` and `osx-arm64` with `--self-contained false`.
- The existing QuotaDesk Windows project built successfully in `Release`, with 0 errors and 5 warnings: one `SettingsForm.Text` member-hiding warning and four nullable-source warnings in `MonitorContext`.
- An initial parallel Linux/macOS restore raced on the spike's shared `obj/project.assets.json`; rerunning macOS restore/publish sequentially succeeded. This was a validation-command race, not a platform compile error.
- Release MVP spikes for Avalonia, Tauri 2, and Electron built and ran locally. Three warmed ~60-second samples were collected for each framework in idle and synthetic Turing modes. The detailed method, medians, ranges, and outlier are in [`spikes/framework-benchmark/report.md`](../../../spikes/framework-benchmark/report.md); raw samples are in `spikes/framework-benchmark/results.csv`.
- Median private memory was 142/179/150 MiB (Avalonia/Tauri/Electron) idle and 132/188/166 MiB with the 8 Hz Turing frame simulation. Median CPU rounded below 0.01% of the host for all three, so this run does not distinguish CPU cost. Median working set was higher for the webview stacks, especially Tauri (338 MiB idle) and Electron (292 MiB idle), due to their process trees.
- One Tauri run reached 606 MiB private memory and 15 processes; the other two were in the 161–192 MiB range with seven processes. The measurement is retained as an outlier and does not support a claim that Tauri consistently uses 606 MiB.
- The Windows MVP result favors Avalonia on measured memory, while the maintainer sees Tauri as a promising cross-platform and agent-editing workflow. Since the measured resource use is currently considered acceptable, neither stack is selected yet; the decision should focus on actual Loft rendering, OS behavior, and maintainability. This Windows-only run does not establish production resource use.
- The synthetic screen workload exercised RGB565 frame creation, tile-diff, and 8 Hz canvas updates only. It deliberately did not open COM3 or send serial data and is not the voxel renderer. Serial libraries exist for .NET `System.IO.Ports`, Rust `serialport`, and Node SerialPort, but actual CH340 discovery, RTS/DTR behavior, Linux permissions, physical throughput, and display response remain untested on macOS/Linux.

#### Follow-up requirements — voxel screen and local data separation

- The Turing screen displays only the existing voxel desktops/Loft. The cost/tokens/limits dashboard is a future main-window feature and must not appear on the Turing screen. The current `SerialMiniScreen` composes `SharedOfficeScene`; preserve that behavior and its independent refresh cadence.
- The benchmark's 8 Hz canvas workload used synthetic shapes and RGB565 conversion/tile-diff; it did not render the voxel scene. Treat it as a renderer microbenchmark, not as a Turing compatibility or final performance result. Compare the actual voxel scene and page/animation behavior in the next rendering benchmark; measure serial transmission separately on hardware.
- Keep database, settings, caches, and credentials local and namespaced by product identity **and channel**. Personal, stable open-source, and open-source `dev` builds must use distinct per-user data directories and distinct credential-store identifiers. Never commit, symlink, silently migrate, or automatically share their SQLite databases or credentials. Use empty/synthetic data for `dev`; any future import must be explicit and user initiated.
- A path service should map each product/channel to the OS application-data convention (Windows LocalAppData; macOS Application Support; Linux XDG data directory). SQLite and mutable files live below that resolved path, never beside the executable or in the Git checkout. This extends the existing `AppPaths` and `QUOTADESK_DATA_DIR` design. Microsoft documents the .NET per-user locations for these systems in [Environment.SpecialFolder](https://learn.microsoft.com/en-us/dotnet/api/system.environment.specialfolder).
- The Windows `dev` and `homolog` environment paths are separate. The script now leaves both isolated and empty by default, and the app status-line cache follows the active `AppPaths.DataDirectory`. Tauri development has a separate bundle identifier and per-app local database. Keep all future database, settings, caches, and credentials below each product/channel data directory; never import or share them implicitly.
- Storage isolation is independent of the UI framework. Avalonia can resolve OS data directories through .NET; Tauri's `app_data_dir` is namespaced by the configured bundle identifier, so assign unique identifiers to personal, stable open-source, and development builds. See [Tauri app-data paths](https://v2.tauri.app/reference/javascript/api/namespacepath/) and [bundle identifier configuration](https://v2.tauri.app/reference/config/). In either stack, keep raw credentials out of SQLite and use an OS-backed secret store or a documented encrypted local vault.
- For a Tauri implementation, keep SQLite access and credential retrieval in Rust repositories/services and expose narrow typed commands to the webview. Tauri's SQL plugin supports SQLite on Windows/macOS/Linux, but a generic SQL interface would give the frontend broader database authority than needed; configure least-privilege capabilities. The Rust `keyring` crate documents use of Windows Credential Manager, macOS Keychain, and Linux Secret Service. Linux behavior still needs validation when Secret Service is unavailable. [Tauri SQL plugin](https://v2.tauri.app/plugin/sql/) · [Tauri capabilities](https://v2.tauri.app/security/capabilities/) · [Rust keyring backends](https://docs.rs/keyring/latest/keyring/v1/index.html).
- For Avalonia, .NET provides an OS-aware per-user data path, but the current credential implementation is Windows DPAPI. The cross-platform candidate needs Keychain and Secret Service adapters instead of reusing DPAPI behind a false portability assumption.

**Still unverified:** The current PC is Windows only. No macOS/Linux application launch, DPI behavior, tray integration, Keychain/Secret Service access, display enumeration, startup behavior, provider discovery, CH340 enumeration, serial permissions, or real screen transfer has been exercised on those systems. Avalonia and Tauri remain candidates, not a final selection. Linux must keep an in-window fallback where the desktop lacks a tray. No full QuotaDesk UI has been migrated: spikes are basic functional scaffolding and final visual refinement waits for approval.

**Language/framework decision:** No commitment to .NET or C# is final. The local .NET 10 SDK was installed to run the Avalonia experiment. If Phase 1 selects Tauri or Electron, it can be removed later; no production project has been retargeted or rewritten because of this tooling install.

**Candidate matrix for the next validation pass:** Windows x64 as the current behavior baseline; macOS Apple Silicon (`osx-arm64`); Ubuntu Linux x64 (`linux-x64`) with both X11 and Wayland considered. Intel macOS, Linux ARM64, additional distributions, and animated notch/dock parity remain open scope decisions. Turing 3.5-inch USB serial screen compatibility is required; OS-specific port discovery and permissions still need validation.

**Next Phase 1 work:** Run the MVP on a real macOS and Linux desktop or VMs; verify tray and fallback behavior; check high-DPI scaling; repeat resource profiling on target OSes and investigate the retained Tauri outlier; render the existing voxel scene on the Turing screen and measure transfer separately; validate personal/open-source/dev data isolation and secure-vault behavior; then compare Tauri and Avalonia using those workflows and decide which meets the product requirements.

### Phase 2 — Extract the local, platform-neutral core

**Purpose:** Allow existing Windows UI and a future cross-platform UI to use the same domain and local data rules.

**Work proposed:**

1. Move provider/account/billing-mode models, capability contracts, quota/usage domain logic, validation, and local persistence behind platform-neutral projects targeting plain `net10.0` where dependencies permit.
2. Keep provider connections distinct: one provider can have a subscription connection and one or more token-priced connections at once.
3. Define explicit capability and fidelity metadata (official API, local app data, manual/unsupported) per connection and OS.
4. Put local paths and credential storage behind interfaces. Keep database migrations local and versioned.
5. Adapt the WinForms application to the extracted contracts with no behavior change.

**Exit criteria:** Core projects compile without Windows UI/drawing/Registry/PInvoke references, and existing Windows provider-management and quota behavior remains intact under the current shell.

### Phase 3 — Isolate Windows integrations and implement secure OS services

**Purpose:** Replace scattered OS calls with swappable platform adapters while preserving the working Windows build.

**Proposed service boundaries:** `IAppPaths`, `ISecretStore`, `IProcessCatalog`, `IStartupRegistration`, `IDisplayService`, `ITrayService`, `IWindowPlacement`, and, if still required, `IUsbDisplayService`.

**Work proposed:**

1. Wrap existing Windows behavior behind these contracts; do not change user-visible behavior in this step.
2. Implement macOS/Linux path resolution using OS conventions, not Windows path assumptions.
3. Select Keychain on macOS and a Linux desktop secret service where available; define behavior when a secure backend is unavailable.
4. Use supported APIs for process discovery and startup registration; avoid shell commands that assume PowerShell or `cmd.exe`.
5. Define display/tray/window behavior separately for each OS.

**Exit criteria:** The Windows adapter passes the agreed behavior checks, and macOS/Linux adapters fail safely with clear unavailable-feature states rather than calling Windows APIs or losing credentials.

### Phase 4 — Port provider connections and local discovery

**Purpose:** Support each provider only where its source and authentication method can be implemented reliably and privately.

**Work proposed:**

1. Port direct official API integrations first where protocol, auth, and local storage are platform-neutral (for example, Anthropic API usage).
2. Adapt Claude/Codex local usage and account discovery using OS-specific configuration roots and executable discovery, marking the source and freshness clearly.
3. Keep provider adapters separate so unsupported providers can be disabled without blocking the rest of the app.
4. Research Antigravity, Windows-specific CLI discovery, and USB mini-screen support independently; do not promise cross-platform parity until equivalent supported mechanisms exist.
5. Keep subscription and token-billed connections as distinct records with independent enablement and status, even when they share one provider brand.

**Exit criteria:** Each supported connection has a per-OS source/auth/fidelity matrix, testable failure messages, and local-only storage. No provider is marked supported based only on being able to launch its Windows executable.

### Phase 5 — Build the shared desktop UI and migrate essential workflows

**Purpose:** Deliver a usable shared UI while preserving the current Windows application during rollout.

**Initial UI scope:** the floating main monitor, provider connection management, settings, app version/build display, core minimize/close/startup flows, and the Turing 3.5-inch USB serial screen.

**Window behavior and visual continuity:** The Tauri Loft-only screen is a rendering MVP, not the target application window. The migrated main monitor must retain the current compact floating/flyout behavior: open near the notification area, remember a user-moved position, support compact/expanded modes and an explicit always-on-top toggle, and hide/minimize through the existing tray/startup flows. Preserve QuotaDesk's established visual language, including its dark palette, voxel Loft, provider cards, typography, density, and interaction hierarchy. Adapt only where OS conventions, DPI/accessibility, or the user's approved final design require it. Validate the behavior on each OS and do visual refinement only for the final approved UI.

**Work proposed:**

1. Create the selected cross-platform shell with shared layouts and localized strings.
2. Migrate settings and provider connection management first, then the main monitoring surface.
3. Reimplement custom GDI+ surfaces with the chosen cross-platform drawing layer. Avoid porting animations before static rendering and accessibility/scaling work.
4. Add tray integration where supported and an in-window fallback where not.
5. Keep notch/dock animation as separately gated optional work, based on Phase 0 priorities. The Turing display remains in scope, with a platform-specific serial adapter and a measured low-refresh renderer.

**Exit criteria:** Required workflows work on each target OS at supported scaling settings, offline/local state remains accessible, and unsupported features explain themselves without crashing.

### Phase 6 — Build, package, and validate each operating system

**Purpose:** Treat OS-specific packaging and runtime behavior as part of the product, not a final manual step.

**Work proposed:**

1. Add CI build/smoke jobs for agreed Windows, macOS, and Linux architectures/RIDs.
2. Test clean install, upgrade, restart, local database migration, secure credential storage, startup behavior, and uninstall/reinstall without data loss.
3. Test Linux on agreed X11 and Wayland desktops, including tray availability and fallback; test macOS window/menu behavior and signing/notarization requirements before any public release plan.
4. Verify no telemetry/network calls occur except explicit provider API requests.
5. Produce local development packages/artifacts for review; release publishing remains a separately approved activity.

**Exit criteria:** CI matrix is green, manual OS checklists are complete, and the maintainer has a per-platform support statement. No public distribution until separately authorized.

### Phase 7 — Controlled Windows transition and future dashboard readiness

**Purpose:** Decide whether the shared shell replaces WinForms on Windows and leave usage dashboards for a later product iteration.

**Work proposed:** Compare the Avalonia shell against the WinForms baseline on functionality, startup, memory, accessibility, display scaling, and maintenance cost. Keep WinForms available until the new shell has passed the agreed Windows acceptance matrix. Decide separately whether/when to retire it.

The core provider and billing-mode contracts should make a future local dashboard possible for cost, tokens, and limits. The preferred visual reference is recorded in [the provider setup and usage dashboard plan](2026-11-25-provider-setup-and-usage-dashboards.md): a T3-inspired dark layout adapted to local provider/connection filters and QuotaDesk's identity. This phase does not implement those panels, background telemetry, or new collection of usage data.

**Exit criteria:** The maintainer records the Windows-shell decision and a separate scope for any future dashboard. Migration is not complete merely because all three OS packages can launch.

## Validation strategy for future implementation

These checks are planned, not run in this proposal:

- Unit/contract checks for provider capability, billing modes, source fidelity, aggregation, and local-store migrations.
- Build checks for each chosen target framework and runtime identifier.
- Platform smoke checks for paths, secure credential store, process discovery, startup registration, tray/window behavior, DPI, and graceful unsupported-feature handling.
- Manual acceptance checks for provider setup and monitor workflows on each supported OS.
- Privacy review confirming that no telemetry or cloud sync was introduced and that network access is limited to user-configured provider endpoints.

## Review focus before implementation

1. Approve the three-OS scope and minimum OS/version/architecture matrix.
2. Compare Tauri and Avalonia against the actual voxel, provider-setup, tray, local-data-isolation, and Turing workflows before selecting the shared shell.
3. Decide which Windows-only features (animated notch/dock, USB mini-screen, Antigravity discovery) are essential for the first cross-platform release.
4. Confirm how the current uncommitted provider work should be preserved and which clean baseline the future branch should use.

No implementation, branch creation, commit, push, package publication, or dashboard work is performed by this proposal.

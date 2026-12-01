# QuotaDesk Tauri Behavior Parity Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Restore the Windows QuotaDesk monitor’s existing provider, quota, settings, tray, floating-window, and Turing behavior in the isolated Tauri edition before extending cross-platform support.

**Architecture:** Treat the WinForms app as the behavior and layout reference, not as a data source. Keep Tauri/Rust as the local desktop host and provider layer, with a small frontend presentation model that reproduces provider ordering, visibility, grouping, and quota rows. Preserve the separate Open Source profile and require users to configure connections in that profile.

**Tech Stack:** Tauri 2, Rust, SQLite, vanilla HTML/CSS/JavaScript, existing Windows Rust test harness, Node UI tests.

**Spec:** User-provided original QuotaDesk screenshots; behavioral reference in src/QuotaDesk/MonitorForm.cs, MonitorForm.Panel.cs, MonitorContext.cs, SettingsForm.cs, ProviderPresentation.cs, ProviderCategories.cs, and source adapters; constraints in apps/desktop/AGENTS.md.

## Global Constraints

- Windows is the first delivery target; keep platform-specific behavior behind Rust cfgs or feature flags.
- Keep SQLite, preferences, and credentials in the isolated Tauri profile at %LOCALAPPDATA%\\com.quotadesk.opensource.dev.
- Never read or copy the WinForms database, its credentials, or personal profile into the Open Source profile.
- Do not add telemetry, analytics, sync, prompt capture, or remote model calls.
- The Turing display shows only the existing voxel offices; no usage dashboard.
- Cost, token, and aggregate usage dashboards remain deferred.
- Do not represent missing provider data as real percentages; show unavailable state and how to connect.

## Review Focus

- Empty or unconfigured provider connections: render honest unavailable states with no fabricated quota values.
- Hidden providers and custom ordering: keep cards, scene rooms, and Turing pages in the same order.
- Multiple tools in a category: show one card/seat and allow selecting the present member as the WinForms version does.
- Stale, expired, partial, and zero-valued quota windows: preserve distinctions and reset messaging.
- Startup, blur, pin, compact, DPI, and monitor changes: retain a usable floating tray panel without leaking state across profiles.

## Files and Responsibilities

- Modify apps/desktop/src-tauri/src/{codex.rs,claude.rs,antigravity.rs,mcp.rs,lib.rs}: local data sources, provider snapshots, profile-backed preferences, and native window commands.
- Create apps/desktop/ui/monitor-model.js: deterministic provider ordering, visibility, category collapse, quota-window presentation, and room-page selection.
- Modify apps/desktop/ui/{index.html,loft.js,styles.css}: monitor layout, card rendering, interactions, and settings navigation.
- Create apps/desktop/tests/monitor-model.test.js: pure frontend behavior tests; include it in the existing test:ui script in apps/desktop/package.json.
- Add focused Rust tests beside the affected source modules, using the existing scripts/test-windows.ps1 harness.
- Update apps/desktop/MIGRATION_STATUS.md and apps/desktop/README.md with verified behavior and remaining account/hardware limits.

## Task 1: Establish a parity contract

**Files:**
- Modify: apps/desktop/MIGRATION_STATUS.md
- Reference: src/QuotaDesk/MonitorForm.cs, src/QuotaDesk/MonitorForm.Panel.cs, src/QuotaDesk/SettingsForm.cs, src/QuotaDesk/MonitorContext.cs

- [ ] Record the reference behavior for provider ordering/visibility, category cards, quota row states, density, hover/menu actions, window sizing, settings tabs, tray actions, and Turing pages.
- [ ] Record the matching Tauri implementation and the observed gap for each behavior; mark data that requires a user-configured connection.
- [ ] Define visual comparison conditions: same 888 px logical width, same Windows scale, same visible providers, and separate screenshots for full and compact modes.
- [ ] Confirm that neither build nor smoke setup imports data from src/QuotaDesk or a personal profile.

**Acceptance:** Every behavior in the reference screenshots has a Tauri implementation target and a concrete pass condition before UI work begins.

## Task 2: Restore provider and quota source behavior

**Files:**
- Modify: apps/desktop/src-tauri/src/codex.rs, claude.rs, antigravity.rs, mcp.rs, lib.rs
- Reference: src/QuotaDesk/CodexAgent.cs, ClaudeIntegration.cs, ClaudeQuota.cs, AntigravityAgent.cs, MagnificAgent.cs, OpenRouterAgent.cs, FigmaAgent.cs

- [ ] Compare each Tauri source with its WinForms counterpart and record the supported local source, refresh interval, cache age, stale handling, and user setup requirement.
- [ ] Ensure Codex and Claude subscription windows, Antigravity model groups, and credit balances carry the fields the monitor needs: label, used percentage or amount, remaining value, reset time/hint, stale state, and error.
- [ ] Preserve the separate billing methods for subscription and API on the same provider; do not merge their balances or overwrite one with the other.
- [ ] Add Rust fixture tests for valid, missing, stale, expired, partial, and zero-usage responses, without checking in account files, tokens, or private payloads.

**Acceptance:** Each configured provider yields the same meaningful quota state as the WinForms source. An unconfigured provider returns no invented values and a specific setup message. The Tauri database remains profile-marked opensource-dev.

## Task 3: Recreate the monitor presentation model

**Files:**
- Create: apps/desktop/ui/monitor-model.js
- Create: apps/desktop/tests/monitor-model.test.js
- Modify: apps/desktop/package.json
- Reference: src/QuotaDesk/ProviderPresentation.cs, ProviderCategories.cs, MonitorForm.Panel.cs

- [ ] Add buildMonitorModel(providers, preferences, pageSize) to apply saved order, hide disabled providers, recover safely if all known providers are hidden, collapse configured categories, and return the selected room page.
- [ ] Add buildQuotaRows(snapshot, providerId) to return real rows plus explicit missing, stale, expired, and credit states; unknown rows must use null values rather than 0%.
- [ ] Add Node tests covering order, visibility, empty visibility, category selection and cycling, page boundaries, two subscription windows, credit balance, and all unknown/stale cases.
- [ ] Add the new test file to npm run test:ui.

**Acceptance:** The same input/preferences produce the same ordered cards and office seats as ProviderPresentation.VisibleInOrder plus ProviderCategories.Collapse in WinForms. Run npm run test:ui and require all tests to pass.

## Task 4: Port the full monitor window

**Files:**
- Modify: apps/desktop/ui/index.html, loft.js, styles.css
- Modify as needed: apps/desktop/src-tauri/src/lib.rs for dynamic window sizing and panel commands
- Reference: src/QuotaDesk/MonitorForm.cs, MonitorForm.Panel.cs, Theme.cs, PixelFont.cs, TrayIconRenderer.cs

- [ ] Replace the generic provider dashboard composition with the reference hierarchy: branded compact header and toolbar, voxel scene, and large provider cards with quota rows.
- [ ] Match the legacy card behavior: provider identity/state, quota labels, prominent usage, bars, remaining amount, reset countdown, stale/error states, click-to-switch depletion/reset detail, provider menu, window visibility, density, and model/category paging.
- [ ] Keep the voxel scene and the cards bound to the same visible provider page; apply configured ordering and category collapse to both.
- [ ] Implement full and compact modes, pinning, dragging/position lock, refresh, hide-to-tray, pending-session menu, and resize/reposition rules equivalent to the WinForms flyout.
- [ ] Add UI behavior tests for panel state transitions that can be tested without hardware or real provider accounts.

**Acceptance:** A same-size screenshot has the same information hierarchy and card density as the original monitor. Navigation changes cards and rooms together. Full/compact, pin, hide, and refresh actions behave as specified; unknown data remains visibly unknown.

## Task 5: Port settings navigation and tray behavior

**Files:**
- Modify: apps/desktop/ui/index.html, loft.js, styles.css
- Modify: apps/desktop/src-tauri/src/lib.rs and profile_storage.rs only for missing preference commands or migration safeguards
- Reference: src/QuotaDesk/SettingsForm.cs, LauncherForm.cs, MonitorContext.cs

- [ ] Organize settings into the legacy General, Appearance, Notices, Data, and Tools tabs; preserve build/version display and a direct entry to the main settings view.
- [ ] Match provider management actions for enabled state, ordering, connection management, refresh interval, notices, startup, panel lock, dock, and Turing configuration where supported.
- [ ] Keep preferences in the isolated Tauri profile; version settings schema migrations and retain safe defaults for existing users.
- [ ] Add tests for persisted defaults, migrated preferences, visible provider ordering, and tab-to-setting visibility.

**Acceptance:** Users can reach every migrated preference from the settings tabs and the tray; a fresh Tauri profile remains separate from the WinForms profile.

## Task 6: Preserve Turing and validate Windows parity

**Files:**
- Modify only if needed: apps/desktop/src-tauri/src/turing.rs, lib.rs, apps/desktop/ui/loft.js
- Update: apps/desktop/MIGRATION_STATUS.md

- [ ] Verify the Turing output contains only voxel offices, uses the same visible-provider order and room paging, and does not include quota cards or dashboard data.
- [ ] From apps/desktop, run cargo fmt --manifest-path src-tauri/Cargo.toml --check, cargo check --manifest-path src-tauri/Cargo.toml --release --features windows-autostart,native-notifications, node --check ui/loft.js, npm run test:ui, and powershell -ExecutionPolicy Bypass -File .\scripts\test-windows.ps1.
- [ ] From the repository root, run git diff --check and powershell -ExecutionPolicy Bypass -File scripts\scan-leaks.ps1 -All.
- [ ] Build the Windows Release and validate tray startup, flyout positioning, scaling, compact mode, settings, provider pages, and local-profile isolation.
- [ ] Capture full and compact screenshots at the reference dimensions; compare against the original image and record any remaining differences instead of claiming parity from compilation alone.
- [ ] Test real provider accounts and physical Turing only when the user has configured the isolated profile/device; document these as pending otherwise.

**Acceptance:** All automated checks pass, the Windows app opens from the tray and behaves like the reference, the Open Source profile remains isolated, and the Turing screen shows only voxel offices.

## Scope Exclusions

- Do not implement the cost/token/aggregate usage dashboard in this plan.
- Do not add provider credentials by copying them from WinForms or other application profiles.
- Do not start Linux/macOS delivery until Windows behavior parity is accepted.

## Suggested Execution Order

Tasks 1–3 establish the behavioral and data contracts. Task 4 depends on those contracts. Task 5 can proceed after the preference model is settled. Task 6 is the acceptance gate for the Windows phase.

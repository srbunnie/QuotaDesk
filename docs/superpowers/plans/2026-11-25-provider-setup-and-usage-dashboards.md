# Provider Setup and Usage Dashboards Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a local provider-connection manager and Cost, Tokens, and Limits dashboards to QuotaDesk, including separate simultaneous billing connections for one provider such as Claude Subscription and Anthropic API.

**Architecture:** Keep the current `IAgentSource` and `ProviderModuleCatalog` responsible for live activity, quota cards, and Loft presentation. Add a separate usage-source layer whose connection instances identify provider, account, billing mode, and source; normalize only usage metadata and quota windows into a local SQLite store under `AppPaths.DataDirectory`. Provider credentials stay in DPAPI-protected per-connection files, and all provider requests are direct, read-only requests initiated by the local app.

**Tech Stack:** Existing C# .NET 10 WinForms app, `System.Text.Json`, Windows DPAPI, and local SQLite via `Microsoft.Data.Sqlite`; existing GDI+ theme conventions for charts.

**Spec:** Product requirements in the conversation on 2026-11-25, captured here. T3 Code is a UX and architecture reference only.

Current iteration: implement local persistence and provider connection setup. The consolidated Cost, Tokens, and Limits dashboards are explicitly deferred to a later iteration and are not exposed in the app.

### Future dashboard visual direction

The user prefers the supplied T3 Code Cost/Tokens and Limits screenshots as UX references for the deferred dashboard. Recreate the information hierarchy in QuotaDesk's visual identity; do not copy T3 branding or assets.

- Keep a compact top filter row for local connections/providers and date range (24 hours, 7, 30, 90 days, custom), plus Cost, Tokens, and Limits view selectors.
- Cost and Tokens views should pair a provider/connection summary with a daily trend chart, then show totals, category breakdowns, and a model/day detail table where the source supports those dimensions.
- Limits should group connection-specific session/weekly/provider windows into readable cards with remaining amount/percentage, progress bars, reset countdown, and stale/unavailable indicators.
- Use provider accent colors sparingly, dark high-contrast surfaces, compact labels, and explicit refresh/last-updated state.
- QuotaDesk is local-only, so translate T3's environment filter into local provider/connection/account filters; do not imply remote environments or synchronization.
- Keep subscription and token-billed connections for the same provider distinct in detail. Combined views may aggregate only compatible measures and must not double-count.
- Preserve honest empty, loading, estimated, stale, partial, and unavailable states. Never turn missing data into zero.

These screenshots are a future design reference only. Dashboard implementation remains deferred, and all existing privacy constraints continue to apply.

## Global Constraints

- No product telemetry, analytics, central account, cloud sync, or QuotaDesk-operated backend.
- Persist only provider configuration, usage counts/cost metadata, and quota snapshots required by the feature; never persist prompts, responses, or file contents.
- Provider secrets never enter `settings.json`, connection JSON, SQLite, logs, screenshots, or commits; store them with DPAPI under `AppPaths.DataDirectory`.
- Existing providers remain read-only; do not send prompts or call model-generation endpoints.
- Only use provider-supported, documented read sources or existing local usage metadata; do not reverse engineer credential stores or undocumented APIs.
- Every provider/account/mode connection has its own stable ID and can be enabled independently.
- Unknown, stale, estimated, unavailable, and exact values remain distinct in the model and UI.
- Keep existing activity cards, account actions, and office screens working; usage dashboards are a separate surface.
- Work on a local `feature/*` branch; never push this feature branch.

## Review Focus

- Same provider with multiple billing modes or accounts: must remain separate in detail, while the combined view must not double-count.
- Disconnected, stale, or partially supported source: must retain the last valid local reading and show its age or unavailability.
- Subscription usage priced at an API-equivalent rate: must never be presented as an actual token bill.
- Unsupported token, price, or quota endpoint: must display “not available” instead of estimating from conversation content.
- App restart, schema upgrade, or local database write failure: must preserve settings and prior valid snapshots without breaking the existing tray app.

---

### Task 1: Add a separate usage and connection domain

**Files:**
- Create: `src/QuotaDesk/UsageModels.cs`
- Create: `src/QuotaDesk/UsageSource.cs`
- Create: `src/QuotaDesk/UsageProviderCatalog.cs`
- Create: `src/QuotaDesk/UsageConnectionStore.cs`
- Create: `src/QuotaDesk/UsageCredentialStore.cs`
- Create: `src/QuotaDesk/UsageChecks.cs`
- Modify: `src/QuotaDesk/AppPaths.cs`
- Modify: `src/QuotaDesk/Program.cs`

**Interfaces:**
- `UsageConnection` carries `Id`, `ProviderId`, `DisplayName`, `BillingMode`, `SourceKind`, `Enabled`, and non-secret adapter settings.
- `UsageCapabilities` independently declares `CanReadLimits`, `CanReadTokenUsage`, `CanReadActualCost`, and `CanEstimateCost`.
- `UsageRecord` carries timestamp, connection ID, model ID, input/output/cache token counts, currency/amount when known, and a cost provenance enum. It has no prompt or response fields.
- `UsageLimitSnapshot` carries connection ID, account label, windows, `CheckedAt`, `Stale`, and an optional unavailable reason.
- `IUsageSource` is:

  ```csharp
  internal interface IUsageSource : IDisposable
  {
      UsageConnection Connection { get; }
      UsageCapabilities Capabilities { get; }
      Task<UsageConnectionStatus> VerifyAsync(CancellationToken cancellationToken);
      Task<IReadOnlyList<UsageRecord>> ReadUsageAsync(DateTimeOffset from, DateTimeOffset to,
          CancellationToken cancellationToken);
      Task<UsageLimitSnapshot> ReadLimitsAsync(CancellationToken cancellationToken);
  }
  ```

- `UsageConnectionStore.Load()` returns configured connections; `Save(IReadOnlyList<UsageConnection>)` atomically replaces the non-secret connection file.
- `UsageCredentialStore.Get(string connectionId)`, `Save(string connectionId, string secret)`, and `Delete(string connectionId)` manage one DPAPI-protected secret per connection.
- `AppPaths` resolves `usage.db`, `usage-connections.json`, and per-connection credential files beneath the selected `DataDirectory`.

- [ ] Define `BillingMode` values for `Subscription`, `TokenMetered`, `Credits`, and `Other`; keep source type (for example local history, provider API, or service status) as a separate field.
- [ ] Define normalized records and capability flags without changing `AgentStatus`, `ProviderSnapshot`, or `IAgentSource`.
- [ ] Implement connection configuration persistence with atomic JSON replacement, validation, and defaults for missing fields.
- [ ] Implement DPAPI credential storage keyed by connection ID; redacted logs may report only the connection ID and failure category.
- [ ] Register built-in usage provider definitions separately from the visual/activity catalog in `ProviderModuleCatalog`.
- [ ] Add `AppPaths` helpers so dev, homolog, and installed builds use their own existing isolated data directories.
- [ ] Add `--selftest-usage <report>` checks for two Claude connections with different billing modes, safe connection persistence, and DPAPI secret round-trip/redaction.
- [ ] Run `scripts/setup.ps1 -NoInstall`, then `src/QuotaDesk/publish-staging/QuotaDesk.exe --selftest-usage out/usage-task1.txt`; expected: exit 0 and every report line starts with `PASS`.

### Task 2: Add a local usage history store and safe aggregation

**Files:**
- Create: `src/QuotaDesk/UsageStore.cs`
- Create: `src/QuotaDesk/UsageAggregation.cs`
- Modify: `src/QuotaDesk/AIUsageMonitor.csproj`
- Modify: `src/QuotaDesk/AppPaths.cs`

**Interfaces:**
- `UsageStore` exposes `InitializeAsync`, `UpsertUsageAsync(records, cancellationToken)`, `SaveLimitsAsync(snapshot, cancellationToken)`, `QueryUsageAsync(query, cancellationToken)`, `QueryLimitsAsync(query, cancellationToken)`, and `PruneAsync(before, cancellationToken)`.
- `UsageAggregation(UsageStore).GetSummaryAsync(query, cancellationToken)` groups records by period, provider, connection, model, and currency; `UsageSummary` returns provider-reported cost, credit spend, subscription fees, estimates, and unpriced usage separately.
- `UsageQuery` contains `[From, To)`, period resolution, optional provider ID, and optional connection ID; no query reads app settings or secrets implicitly.

- [ ] Add a local SQLite dependency and create the database only under `AppPaths.DataDirectory`.
- [ ] Store token counts, timestamps, model IDs, connection IDs, quota windows, and cost provenance only; do not store raw provider payloads.
- [ ] Make record ingestion idempotent using a stable source record key so rescans do not duplicate totals.
- [ ] Implement range queries and aggregation for daily cost/token series plus provider/model breakdowns.
- [ ] Separate subscription fee, API actual/estimated token cost, credit spend, and optional API-equivalent reference amounts.
- [ ] Add local retention settings and pruning that never removes data while a query is using it.
- [ ] Preserve existing `CreditUsageTracker` files and behavior during the initial rollout; use them as source data where available instead of silently deleting or reinterpreting them.
- [ ] Extend `--selftest-usage <report>` with duplicate-ingestion, date-range aggregation, and local pruning checks.
- [ ] Run `scripts/setup.ps1 -NoInstall`, then `src/QuotaDesk/publish-staging/QuotaDesk.exe --selftest-usage out/usage-task2.txt`; expected: exit 0 and every report line starts with `PASS`.

### Task 3: Build the provider connection manager

**Files:**
- Create: `src/QuotaDesk/UsageProvidersForm.cs`
- Create: `src/QuotaDesk/UsageConnectionForm.cs`
- Modify: `src/QuotaDesk/SettingsForm.cs`
- Modify: `src/QuotaDesk/LauncherForm.cs`
- Modify: `src/QuotaDesk/MonitorContext.cs`
- Modify: `src/QuotaDesk/Lang.cs`

**Interfaces:**
- `UsageProvidersForm(IReadOnlyList<UsageProviderDefinition> providers, UsageConnectionStore connections,
  Func<UsageConnection, IUsageSource> createSource)` provides connection management and raises `ConnectionsChanged` and `OpenDashboardRequested` events.
- `UsageConnectionForm(UsageProviderDefinition provider, UsageConnection? existing)` returns a validated `UsageConnection` and secret as separate values; cancel returns no connection and does not persist a secret.
- `MonitorContext` owns usage sources and the usage store for the app lifetime, independently of its activity-source list.

- [ ] Add a **Providers** management entry point from the control center and Settings without removing the existing “add a tool” guide.
- [ ] Render provider rows with logo/name, connection instances, billing mode, connection status, capability summary, enable toggle, and last-check time.
- [ ] Implement an **Add provider** flow: select provider, select connection type, enter required settings, save, then run an explicit “Verify connection” action.
- [ ] Support multiple connections for the same provider; seed the design with separate Claude Subscription and Anthropic API entries that can both be enabled.
- [ ] Provide edit, disable, remove, reconnect/switch account, and refresh actions per connection; remove associated DPAPI material only after the user chooses to remove that connection.
- [ ] Keep secrets masked and out of connection config; OAuth/browser flow begins only after an explicit user action.
- [ ] Keep provider visibility/order in the existing office settings separate from connection enabled state.
- [ ] Localize all new visible strings with `L.T` in Portuguese and English.
- [ ] Add an offline provider-management preview command and inspect its rendered image; verify add/edit/remove actions and account modes are visible without loading real credentials.
- [ ] Run `scripts/setup.ps1 -NoInstall`, `--selftest-usage`, and the provider preview; expected: build and checks exit 0, preview shows the provider catalog with independent Claude subscription and API connection rows.

### Task 4: Connect existing data sources and add only verified usage readers

**Files:**
- Create: `src/QuotaDesk/ClaudeSubscriptionUsageSource.cs`
- Create: `src/QuotaDesk/AnthropicApiUsageSource.cs` only after an official supported usage/cost read method is confirmed
- Create: provider-specific usage adapters only for providers with documented or already-supported read sources
- Modify: `src/QuotaDesk/ClaudeQuota.cs`
- Modify: `src/QuotaDesk/CodexClient.cs`
- Modify: `src/QuotaDesk/OpenRouterAgent.cs`
- Modify: `src/QuotaDesk/MagnificAgent.cs`
- Modify: `src/QuotaDesk/UsageProviderCatalog.cs`

**Interfaces:**
- Each adapter implements `IUsageSource` and declares exact capabilities; it never launches an agent or model request.
- Existing `ClaudeQuota` remains the local subscription-limit reader; the new Claude subscription connection wraps its supported limit data without merging it with the Anthropic API connection.
- Existing credit providers expose their reported balance/spend through usage records with the provider’s native currency/unit and provenance.

- [ ] Audit each candidate source against current provider documentation and the existing QuotaDesk read path before implementation.
- [ ] Reuse current supported quota sources for Claude, Codex, Antigravity, Magnific, and OpenRouter where their account identity and data semantics are clear.
- [ ] Implement Claude subscription limits and Anthropic API usage as separate connections; only implement API cost/token reads if an official supported read source exists.
- [ ] For local history sources, parse only documented usage metadata fields (model, timestamp, token counts, recorded cost); skip message content and credentials.
- [ ] Do not claim tokens or actual cost for sources that expose only a quota percentage or prepaid balance.
- [ ] Add per-source timeout, cancellation, refresh serialization, stale-value preservation, and explicit unavailable reasons following the existing adapter conventions.
- [ ] Deduplicate account and usage records only when a stable provider identity/source key proves they refer to the same account/event; never merge merely by display name.

### Task 5: Add Cost, Tokens, and Limits dashboard views

**Files:**
- Create: `src/QuotaDesk/UsageDashboardForm.cs`
- Create: `src/QuotaDesk/UsageChart.cs`
- Modify: `src/QuotaDesk/LauncherForm.cs`
- Modify: `src/QuotaDesk/MonitorContext.cs`
- Modify: `src/QuotaDesk/Theme.cs`
- Modify: `src/QuotaDesk/Lang.cs`

**Interfaces:**
- `UsageDashboardForm(UsageStore store, UsageAggregation aggregation, IReadOnlyList<UsageConnection> connections,
  Func<CancellationToken, Task> refresh)` owns date/provider/connection filters and view selection.
- `UsageChart` receives a normalized series and renders it using existing GDI+ theme colors; it does not own data collection or aggregation.

- [ ] Add **Usage** access from the control center and tray menu; opening the dashboard must not launch providers or trigger authentication.
- [ ] Implement Cost, Tokens, and Limits views with range filters (24 hours, 7, 30, and 90 days), provider/connection filters, refresh state, and last-updated timestamps.
- [ ] Cost view separates actual provider-reported cost, estimated token pricing, subscription fees, credit spend, and unpriced usage; show model-level and provider-level breakdowns.
- [ ] Tokens view separates input, output, cache read, and cache write where available; show model-level breakdowns and daily trend.
- [ ] Limits view shows each connection/account’s available session, weekly, monthly, credit, or provider-defined windows with remaining percentage/amount, reset countdown, and stale/unavailable state.
- [ ] Keep same-provider connections distinct in details and stacked segments. Combined provider totals aggregate only compatible measures and avoid double-counting.
- [ ] Use the T3-inspired dark dashboard structure and controls while keeping QuotaDesk’s visual identity; do not copy T3 branding or assets.
- [ ] Render empty, loading, partial, stale, unpriced, and unavailable states honestly; never substitute zero for missing data.

### Task 6: Document privacy, connection setup, and feature limits

**Files:**
- Modify: `tutoriais/conectar-ferramentas.md`
- Modify: `README.md`
- Modify: `README.en.md`
- Modify: `SECURITY.md`
- Modify: `AGENTS.md`

- [ ] Document adding, verifying, editing, disabling, and removing a provider connection, including two simultaneous Claude billing modes.
- [ ] Document which providers report subscription limits, token counts, actual spend, estimates, or no data; avoid promising unsupported endpoints.
- [ ] Update the privacy section with the exact outbound destinations used by enabled integrations and confirm no QuotaDesk telemetry or cloud sync exists.
- [ ] Document local retention, deleting local usage history, and the distinction between subscription fees, API bills, and API-equivalent estimates.
- [ ] Update agent instructions with the new usage-source boundary and the rule that usage adapters never read prompts, responses, or other tools’ credentials.
- [ ] Run the existing build, provider checks, UI preview, and leak scan only when the implementation is authorized and underway; do not publish or push this feature branch.

## Acceptance Criteria

- A user can add and verify a provider connection from the app, and manage several connections for the same provider independently.
- Claude Subscription and Anthropic API can both be enabled at once and remain separate in account details, cost types, and limit windows.
- Cost, Tokens, and Limits each have filters, useful breakdowns, refresh state, and honest unavailable/partial/stale states.
- Token and cost history contains usage metadata only; no prompt, response, file content, auth token, or provider raw payload is stored.
- All QuotaDesk data and credentials remain under the local app data directory and OS-protected credential storage; no telemetry or cloud service is added.
- Existing tray, office, mini-screen, quota cards, and provider visibility behavior continue to work.

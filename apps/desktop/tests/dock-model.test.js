import test from "node:test";
import assert from "node:assert/strict";
import { filterVisibleWindows, formatResetCredits, orderedVisibleProviders, refreshIntervalMilliseconds } from "../ui/dock-model.js";

const providerIds = ["codex", "claude", "antigravity"];

test("respects an intentionally empty provider visibility list", () => {
  assert.deepEqual(orderedVisibleProviders({
    provider_order: providerIds,
    visible_providers: [],
  }, providerIds), []);
});

test("orders only known providers that are visible", () => {
  assert.deepEqual(orderedVisibleProviders({
    provider_order: ["claude", "unknown", "codex", "antigravity"],
    visible_providers: ["codex", "antigravity"],
  }, providerIds), ["codex", "antigravity"]);
});

test("uses the default provider order only when settings are missing", () => {
  assert.deepEqual(orderedVisibleProviders({}, providerIds), providerIds);
});

test("matches each supported provider refresh interval", () => {
  assert.equal(refreshIntervalMilliseconds(15), 15_000);
  assert.equal(refreshIntervalMilliseconds("30"), 30_000);
  assert.equal(refreshIntervalMilliseconds(60), 60_000);
});

test("falls back to the default interval for unsupported values", () => {
  assert.equal(refreshIntervalMilliseconds(5), 15_000);
  assert.equal(refreshIntervalMilliseconds(undefined), 15_000);
});

test("bubble forecast compares the spend with an even pace", async () => {
  const { quotaForecast } = await import("../ui/dock-model.js");
  const now = 1_000_000;
  // 5 h window, 2 h elapsed (40% of it) and 28% used: 12 points under pace, lasts until reset.
  const relaxed = quotaForecast({ label: "5 horas", used_percent: 28, resets_at: now + 3 * 3600 }, now);
  assert.equal(relaxed.renewal, "Renova em 3h 00min");
  assert.deepEqual(relaxed.pace, { text: "12 pts de folga", tone: "good" });
  assert.equal(relaxed.forecast.text, "Dura até renovar · sobram ~30%");
  assert.equal(relaxed.forecast.tone, "good");
  // Same elapsed time with 80% used runs out before the reset.
  const tight = quotaForecast({ label: "5 horas", used_percent: 80, resets_at: now + 3 * 3600 }, now);
  assert.equal(tight.pace.tone, "bad");
  assert.match(tight.forecast.text, /^Esgota em ~30min/);
  assert.equal(tight.forecast.tone, "bad");
});

test("bubble forecast says nothing it cannot know", async () => {
  const { quotaForecast } = await import("../ui/dock-model.js");
  const now = 1_000_000;
  assert.deepEqual(quotaForecast({ label: "Créditos", used_percent: 40, amount: "$3.20" }, now), { renewal: "", pace: null, forecast: null });
  assert.equal(quotaForecast({ label: "Semanal", used_percent: 50, resets_at: now + 86400 }, now, true).forecast.tone, "muted");
  assert.equal(quotaForecast({ label: "Semanal", used_percent: 100, resets_at: now + 7200 }, now).forecast.text, "Esgotada · volta em 2h 00min");
});

test("filterVisibleWindows honors 5h, weekly, and API cost vs credits toggles", () => {
  const timeWindows = [
    { label: "5 horas", used_percent: 25 },
    { label: "Semanal", used_percent: 40 },
    { label: "Custo API (30d)", amount: "US$ 4,20 gastos", used_percent: 0 },
  ];
  assert.deepEqual(
    filterVisibleWindows(timeWindows, "claude", { show_five_hour: false, show_weekly: true, credit_display_mode: "api_cost" }).map((w) => w.label),
    ["Semanal", "Custo API (30d)"]
  );
  assert.deepEqual(
    filterVisibleWindows(timeWindows, "claude", { show_five_hour: true, show_weekly: true, credit_display_mode: "credits" }).map((w) => w.label),
    ["5 horas", "Semanal"]
  );

  const creditWindows = [
    { label: "Saldo", used_percent: 30, amount: "US$ 14,00 de US$ 20,00" },
    { label: "Custo API", used_percent: 30, amount: "US$ 6,00 gastos" },
  ];
  assert.deepEqual(
    filterVisibleWindows(creditWindows, "openrouter", { credit_display_mode: "credits" }).map((w) => w.label),
    ["Saldo"]
  );
  assert.deepEqual(
    filterVisibleWindows(creditWindows, "openrouter", { credit_display_mode: "api_cost" }).map((w) => w.label),
    ["Custo API"]
  );
  assert.deepEqual(
    filterVisibleWindows(creditWindows, "openrouter", { credit_display_mode: "both" }).map((w) => w.label),
    ["Saldo", "Custo API"]
  );
});

test("formatResetCredits formats available count and future expiry", () => {
  const now = 1_796_000_000;
  assert.equal(formatResetCredits(null, now), null);
  const two = formatResetCredits({ available: 2, expirations: [now + 11 * 86400 + 7 * 3600, now - 60] }, now);
  assert.equal(two.available, 2);
  assert.equal(two.badge, "↻ 2");
  assert.equal(two.countLabel, "2 resets disponíveis");
  assert.equal(two.expiryShort, "expira em 11d 7h");
  const zero = formatResetCredits({ available: 0, expirations: [] }, now);
  assert.equal(zero.countLabel, "0 resets disponíveis");
  assert.equal(zero.expiryShort, "");
});

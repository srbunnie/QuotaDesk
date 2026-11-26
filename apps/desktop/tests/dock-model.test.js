import test from "node:test";
import assert from "node:assert/strict";
import { orderedVisibleProviders, refreshIntervalMilliseconds } from "../ui/dock-model.js";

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

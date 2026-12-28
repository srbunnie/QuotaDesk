import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import * as model from "../ui/monitor-model.js";

const html = readFileSync(new URL("../ui/index.html", import.meta.url), "utf8");

test("the physical USB screen is separate from desktop window and dock preferences", () => {
  const usb = html.match(/data-settings-page="tela-usb"[^>]*>([\s\S]*?)(?=<div class="settings-page")/)?.[1];
  assert.ok(usb?.includes('id="turing-toggle"'));
  assert.ok(!usb.includes('id="dock-monitor"'));
  assert.ok(!usb.includes('id="panel-resolution"'));
  assert.ok(model.isSettingsPageVisible("tela-usb", "tela-usb"));
  assert.ok(model.isSettingsPageVisible("cartoes", "cartoes"));
});

test("a saved connection can have no reading, an old reading, or a current reading", () => {
  assert.equal(model.quotaReadingState(null), "pending");
  assert.equal(model.quotaReadingState({ windows: [], error: "erro" }), "offline");
  assert.equal(model.quotaReadingState({ windows: [{}], stale: true }), "stale");
  assert.equal(model.quotaReadingState({ windows: [{}], stale: true, error: "erro" }), "stale");
  assert.equal(model.quotaReadingState({ windows: [{}] }), "live");
  // Current windows with an error: a warning about something else, such as the API cost.
  assert.equal(model.quotaReadingState({ windows: [{}], error: "aviso" }), "live");
});

test("a failed attempt never advances the most recent valid reading", () => {
  const readings = new Map([["codex", 100]]);
  model.recordValidReading(readings, "codex", { windows: [{}], stale: true, error: "erro", checked_at: 200 });
  model.recordValidReading(readings, "claude", { windows: [{}], stale: true, checked_at: 80 });
  assert.equal(readings.get("codex"), 100);
  assert.equal(readings.get("claude"), 80);
  model.recordValidReading(readings, "codex", { windows: [{}], checked_at: 250 });
  assert.equal(readings.get("codex"), 250);
});

test("account settings and card visibility appear in their own tabs", () => {
  const panel = name => html.split(`data-settings-page="${name}"`)[1]?.split('<div class="settings-page"')[0] ?? "";
  assert.match(panel("conexoes"), /id="provider-link-settings-list"/);
  assert.doesNotMatch(panel("conexoes"), /id="provider-settings-list"/);
  assert.match(panel("cartoes"), /id="provider-settings-list"/);
});

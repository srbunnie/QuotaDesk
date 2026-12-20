import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const html = readFileSync(new URL("../ui/index.html", import.meta.url), "utf8");
const settings = html.match(/<dialog id="settings-dialog"[\s\S]*?<\/dialog>/)[0];

test("settings controls announce their purpose independently of their current value", () => {
  const controls = [...settings.matchAll(/<(?:select\b|button\b(?=[^>]*class="switch"))[^>]*>/g)];
  assert.ok(controls.length >= 20);
  for (const [tag] of controls) {
    const id = tag.match(/\bid="([^"]+)"/)?.[1];
    assert.ok(id, tag);
    const label = tag.match(/aria-labelledby="([^"]+)"/)?.[1];
    assert.ok(label || /aria-label="[^"]+"/.test(tag), id);
    if (label) assert.ok(settings.includes(`id="${label}"`), id);
  }
});

test("each settings tab names and controls its own tab panel", () => {
  const tabs = [...settings.matchAll(/<button[^>]*role="tab"[^>]*data-settings-tab="([^"]+)"[^>]*>/g)];
  assert.ok(tabs.length >= 6);
  for (const [tag, name] of tabs) {
    assert.ok(tag.includes(`id="settings-tab-${name}"`), name);
    assert.ok(tag.includes(`aria-controls="settings-page-${name}"`), name);
    const panel = settings.split("\n").find(line => line.includes(`data-settings-page="${name}"`));
    assert.ok(panel?.includes('role="tabpanel"'), name);
    assert.ok(panel.includes(`aria-labelledby="settings-tab-${name}"`), name);
  }
});

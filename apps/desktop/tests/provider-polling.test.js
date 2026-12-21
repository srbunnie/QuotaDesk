import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const source = readFileSync(new URL("../ui/loft.js", import.meta.url), "utf8");
const polling = source.slice(
  source.indexOf("function scheduleProviderPolling("),
  source.indexOf('$("#previous").addEventListener'),
);

function runPolling({ panelVisible, turingProviders }) {
  const callbacks = [];
  const refreshed = [];
  const selected = ["codex", "claude", "antigravity", "magnific", "openrouter"];
  vm.runInNewContext(polling + "\nscheduleProviderPolling(30);", {
    panelVisible,
    turingActive: () => turingProviders !== null,
    visibleProviders: selected,
    visibleTuringProviders: () => turingProviders ?? [],
    Date, Math, providerPollTimers: [], uiDemoMode: false,
    setInterval(callback, delay) { callbacks.push({ callback, delay }); return callbacks.length; },
    clearInterval() {}, updateRefreshRing() {}, markProviderPollStarted() {},
    refreshStatuses() {}, refreshPendingSessions() {},
    refreshProviderQuota(id) { refreshed.push(id); },
    refreshAntigravity() { refreshed.push("antigravity"); },
    refreshMcpQuota(id) { refreshed.push(id); },
  });
  for (const { callback } of callbacks) callback();
  return refreshed.sort();
}

test("the hidden panel refreshes supported Turing quotas and skips paused integrations", () => {
  const turingProviders = ["codex", "claude", "magnific", "openrouter"];
  assert.deepEqual(runPolling({ panelVisible: false, turingProviders }), ["claude", "codex", "openrouter"]);
});

test("a hidden panel without Turing does not refresh provider quotas", () => {
  assert.deepEqual(runPolling({ panelVisible: false, turingProviders: null }), []);
});

test("a provider visible in both outputs is queried only once per polling cycle", () => {
  assert.deepEqual(runPolling({ panelVisible: true, turingProviders: ["codex", "antigravity"] }),
    ["antigravity", "claude", "codex", "openrouter"]);
});
test("Turing timers are armed only while an output is active and animation stays optional", () => {
  const start = source.indexOf("function scheduleTuringPaging(");
  const end = source.indexOf("try { const p=await window.__TAURI__.core.invoke", start);
  const activeTimers = new Set();
  let nextTimer = 0;
  const ctx = {
    active: false, turingPageSeconds: 8, turingPageTimer: null, turingAnimationTimer: null,
    turingShowPersonas: true, animatePersonas: true, animateMonitors: false,
    turingActive: () => ctx.active,
    window: {
      setInterval() { activeTimers.add(++nextTimer); return nextTimer; },
      clearInterval(timer) { activeTimers.delete(timer); },
    },
    setInterval() { activeTimers.add(++nextTimer); return nextTimer; },
  };
  vm.runInNewContext(source.slice(start, end), ctx);
  assert.equal(activeTimers.size, 0);
  ctx.active = true;
  ctx.scheduleTuringPaging();
  ctx.syncTuringAnimationTimer();
  assert.equal(activeTimers.size, 2);
  ctx.animatePersonas = false;
  ctx.syncTuringAnimationTimer();
  assert.equal(activeTimers.size, 1);
  ctx.active = false;
  ctx.scheduleTuringPaging();
  assert.equal(activeTimers.size, 0);
});

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";
import { TRAY_TOOLTIP_LIMIT, readingAge, trayTooltip, wholePercent } from "../ui/tray-model.js";

const source = readFileSync(new URL("../ui/loft.js", import.meta.url), "utf8");
const entry = (name, extra = {}) =>
  ({ name, density: "full", remaining: 69, stale: false, age: "", activity: "trabalhando", ...extra });

test("a current balance shows the activity and an old one shows its age instead", () => {
  assert.equal(trayTooltip([entry("Codex")]), "Codex: 69% restante · trabalhando");
  assert.equal(trayTooltip([entry("Claude", { stale: true, age: "há 12 min" })]), "Claude: 69% (há 12 min)");
  assert.equal(trayTooltip([entry("Claude", { stale: true })]), "Claude: 69% (antigo)");
});

test("an exhausted quota is not confused with a missing reading", () => {
  assert.equal(trayTooltip([entry("Codex", { remaining: 0 })]), "Codex: 0% restante · trabalhando");
  assert.equal(trayTooltip([entry("Codex", { remaining: null })]), "Codex: sem dados");
});

test("every provider keeps its balance within the Windows limit", () => {
  const names = ["Codex", "Claude", "Magnific", "Antigravity", "Figma Agent", "OpenRouter"];
  const text = trayTooltip(names.map((name) => entry(name)));
  assert.ok(text.length <= TRAY_TOOLTIP_LIMIT, `${text.length}`);
  assert.deepEqual(text.split("\n"), names.map((name) => `${name}: 69%`));
});

test("text that still does not fit drops whole lines and says so", () => {
  const text = trayTooltip(Array.from({ length: 12 }, (_, i) => entry(`Provedor ${i}`)));
  assert.ok(text.length <= TRAY_TOOLTIP_LIMIT);
  const lines = text.split("\n");
  assert.equal(lines.pop(), "…");
  assert.ok(lines.length > 0 && lines.every((line) => line.endsWith(": 69%")));
});

test("reading ages are short and never negative", () => {
  assert.equal(readingAge(undefined, 1000), "");
  assert.equal(readingAge(2000, 1000), "há menos de 1 min");
  assert.equal(readingAge(0, 59 * 60), "há 59 min");
  assert.equal(readingAge(0, 3 * 3600), "há 3 h");
  assert.equal(readingAge(0, 72 * 3600), "há 3 d");
});

test("rounding never turns an almost empty balance into zero, nor an almost full one into 100%", () => {
  for (const [value, whole] of [[0, 0], [0.3, 1], [1, 1], [42.4, 42], [99.7, 99], [100, 100]]) {
    assert.equal(wholePercent(value), whole, String(value));
  }
});

test("reduced motion stops the loft and the weather", () => {
  const body = (name) => source.slice(source.indexOf(`function ${name}()`), source.indexOf("\n}", source.indexOf(`function ${name}()`)) + 2);
  const run = (matches) => {
    const context = vm.createContext({
      sceneMode: "loft", reducedMotion: { matches }, animatePersonas: true, animateMonitors: true, panelVisible: true,
      loftAnimationReady: false, weatherAnimation: null, weatherTick: 0, render() {}, running: null,
      isLively: () => true, currentSky: () => ({ kind: "rain" }), setInterval: () => 1, clearInterval() {},
    });
    vm.runInContext(`const loftAnimation = { start() { running = true; }, stop() { running = false; } };
${body("startLoftAnimation")}
${body("ensureWeatherAnimation")}
startLoftAnimation(); ensureWeatherAnimation();`, context);
    return [context.running, context.weatherAnimation !== null];
  };
  assert.deepEqual(run(false), [true, true]);
  assert.deepEqual(run(true), [false, false]);
});

test("a background reading updates the hidden panel once and never the visible one", () => {
  const start = source.indexOf("function applyBackgroundReading(");
  const code = source.slice(start, source.indexOf("\n}", start) + 2);
  const run = (panelVisible, providers) => {
    const calls = [];
    vm.runInNewContext(`${code}\napplyBackgroundReading(${JSON.stringify(providers)});`, {
      panelVisible, providerUiReady: true, Array,
      refreshStatuses: () => { calls.push("statuses"); },
      refreshProviderQuota: (id) => { calls.push(id); },
      refreshAntigravity: () => { calls.push("antigravity"); },
      refreshMcpQuota: (id) => { calls.push(id); },
    });
    return calls;
  };
  assert.deepEqual(run(true, ["codex"]), []);
  assert.deepEqual(run(false, ["codex", "claude", "antigravity", "openrouter"]),
    ["statuses", "codex", "claude", "antigravity", "openrouter"]);
  assert.deepEqual(run(false, []), ["statuses"]);
});

test("no text shown to the user carries a broken UTF-8 sequence", () => {
  const files = ["../ui/loft.js", "../ui/dock.js", "../ui/index.html", "../ui/dock.html",
    "../src-tauri/src/lib.rs", "../src-tauri/src/connections.rs"];
  for (const file of files) {
    const text = readFileSync(new URL(file, import.meta.url), "utf8");
    assert.equal(text.match(/[\u00c3\u00c2][\u0080-\u00bf]/u)?.[0], undefined, file);
  }
});

test("a late tray failure does not undo a newer update, and a failed update is sent again", async () => {
  const source = readFileSync(new URL("../ui/loft.js", import.meta.url), "utf8");
  const start = source.indexOf("function syncTrayIcon()");
  const body = source.slice(start, source.indexOf("\n}", start) + 2);
  const pending = [];
  let tooltip = "A";
  const context = vm.createContext({
    lastTrayPayloadKey: "", lastTrayRequest: 0, updateBrandMark() {},
    buildTrayGauges: () => ({ gauges: [], tooltip }),
    window: { __TAURI__: { core: { invoke: () => new Promise((resolve, reject) => pending.push({ resolve, reject })) } } },
  });
  vm.runInContext(body, context);
  const send = (value) => { tooltip = value; context.syncTrayIcon(); };
  const settle = () => new Promise((resolve) => setImmediate(resolve));

  send("A"); send("B"); send("A");
  assert.equal(pending.length, 3);
  pending[0].reject(new Error("falha antiga"));
  await settle();
  send("A");
  assert.equal(pending.length, 3);
  pending[2].reject(new Error("falha atual"));
  await settle();
  send("A");
  assert.equal(pending.length, 4);
});

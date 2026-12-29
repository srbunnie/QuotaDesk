import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";
import { filterVisibleWindows, formatResetCredits, quotaWindowKind, windowDurationSeconds } from "../ui/dock-model.js";
import { buildQuotaRows, quotaReadingState, recordValidReading } from "../ui/monitor-model.js";
import { readingAge, wholePercent } from "../ui/tray-model.js";

const loftSource = readFileSync(new URL("../ui/loft.js", import.meta.url), "utf8");
const stylesSource = readFileSync(new URL("../ui/styles.css", import.meta.url), "utf8");
const htmlSource = readFileSync(new URL("../ui/index.html", import.meta.url), "utf8");

function extractQuotaHelpers() {
  const start = loftSource.indexOf("function actionableQuotaError(");
  const end = loftSource.indexOf("function appendCreditPacePlaceholder(", start);
  assert.ok(start > 0 && end > start, "Quota rendering functions not found in ui/loft.js");
  return loftSource.slice(start, end);
}

function makeFakeDom() {
  class FakeClassList {
    constructor(el) { this.el = el; this.set = new Set(); }
    syncFrom(str) { this.set = new Set(String(str || "").split(/\s+/).filter(Boolean)); }
    add(...names) { names.forEach((n) => this.set.add(n)); this.el._className = [...this.set].join(" "); }
    remove(...names) { names.forEach((n) => this.set.delete(n)); this.el._className = [...this.set].join(" "); }
    toggle(name, force) {
      const next = force === undefined ? !this.set.has(name) : Boolean(force);
      if (next) this.set.add(name); else this.set.delete(name);
      this.el._className = [...this.set].join(" ");
      return next;
    }
    contains(name) { return this.set.has(name); }
  }
  class FakeElement {
    constructor(tag) {
      this.tagName = tag.toUpperCase();
      this.children = [];
      this.attrs = {};
      this.dataset = {};
      this.style = {};
      this.hidden = false;
      this.title = "";
      this._text = "";
      this._className = "";
      this.classList = new FakeClassList(this);
      this.listeners = {};
    }
    get className() { return this._className; }
    set className(v) { this._className = String(v); this.classList.syncFrom(v); }
    get textContent() { return this.children.length ? this.children.map((c) => c.textContent).join(" ") : this._text; }
    set textContent(v) { this.children = []; this._text = String(v ?? ""); }
    append(...nodes) { this.children.push(...nodes); }
    prepend(...nodes) { this.children.unshift(...nodes); }
    replaceChildren(...nodes) { this.children = [...nodes]; }
    setAttribute(k, v) { this.attrs[k] = String(v); }
    getAttribute(k) { return this.attrs[k] ?? null; }
    addEventListener(type, fn) { (this.listeners[type] ||= []).push(fn); }
    findAll(pred, out = []) {
      if (pred(this)) out.push(this);
      for (const child of this.children) child.findAll(pred, out);
      return out;
    }
  }
  return {
    FakeElement,
    document: {
      body: { classList: { contains: () => false } },
      createElement: (tag) => new FakeElement(tag),
    },
  };
}

function createRenderContext(nowSeconds) {
  const { FakeElement, document } = makeFakeDom();
  const validQuotaReadings = new Map();
  const ctx = {
    document,
    Date: class extends Date {
      constructor(...args) { super(...(args.length ? args : [nowSeconds * 1000])); }
      static now() { return nowSeconds * 1000; }
    },
    Math, Number, String, Boolean, Array, Map, Set,
    filterVisibleWindows, formatResetCredits, quotaWindowKind, windowDurationSeconds,
    buildQuotaRows, quotaReadingState, recordValidReading, readingAge, wholePercent,
    validQuotaReadings,
    showFiveHour: true,
    showWeekly: true,
    creditDisplayMode: "both",
    hiddenWindows: {},
    uiDemoMode: false,
    shownQuota: (id) => cards.get(id).lastQuota,
    renderGroupPicker() {},
    antigravityRetryButton: () => new FakeElement("button"),
    filterQuotaWindowsForProvider: (id, windows) => filterVisibleWindows(windows, id, {
      show_five_hour: true, show_weekly: true, credit_display_mode: "both", hidden_windows: ctx.hiddenWindows,
    }),
    prioritizeQuotaWindows: (windows) => [...windows].slice(0, 3),
    formatFreshnessTimestamp: (epoch) => `12:00:${String(epoch % 60).padStart(2, "0")}`,
    appendCreditPacePlaceholder() {},
    applyCardFreshness() {},
    syncTrayIcon() {},
  };
  const cards = new Map();
  vm.runInNewContext(extractQuotaHelpers(), ctx);
  const makeCard = (providerId) => {
    const card = new FakeElement("div");
    card.dataset.provider = providerId;
    const limits = new FakeElement("div");
    const resetBadge = new FakeElement("span");
    cards.set(providerId, { card, limits, resetBadge });
    return cards.get(providerId);
  };
  return { ctx, makeCard };
}

function luminance(hex) {
  const n = parseInt(hex.slice(1), 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrastRatio(bg, fg) {
  const l1 = luminance(bg), l2 = luminance(fg);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

test("renderQuota distinguishes live, exhausted (0%), stale with age, expired, and missing states without relying on color alone", () => {
  const now = Math.floor(Date.now() / 1000);
  const { ctx, makeCard } = createRenderContext(now);

  // 1. Live + exhausted (0% remaining)
  const claudeCard = makeCard("claude");
  ctx.renderQuota(claudeCard, {
    checked_at: now - 30,
    windows: [
      { label: "5 HORAS", used_percent: 35, resets_at: now + 7200 },
      { label: "SEMANAL", used_percent: 100, resets_at: now + 86400 },
    ],
  });
  const claudeRows = claudeCard.limits.findAll((el) => el.classList.contains("quota-row"));
  assert.equal(claudeRows.length, 2);
  assert.equal(claudeRows[0].dataset.quotaState, "live");
  assert.match(claudeRows[0].textContent, /35%/);
  assert.match(claudeRows[0].textContent, /usado/);
  assert.match(claudeRows[0].textContent, /65% restante/);

  assert.equal(claudeRows[1].dataset.quotaState, "exhausted");
  assert.ok(claudeRows[1].classList.contains("is-exhausted"));
  assert.match(claudeRows[1].textContent, /esgotada/i);
  assert.match(claudeRows[1].textContent, /0% restante/);

  // 2. Stale (with age) + expired (already reset window)
  const codexCard = makeCard("codex");
  ctx.renderQuota(codexCard, {
    checked_at: now - 13 * 60,
    stale: true,
    windows: [
      { label: "5 HORAS", used_percent: 40, resets_at: now + 3600 },
      { label: "SEMANAL", used_percent: 82, resets_at: now - 120 },
    ],
  });
  const codexRows = codexCard.limits.findAll((el) => el.classList.contains("quota-row"));
  assert.equal(codexRows[0].dataset.quotaState, "stale");
  assert.ok(codexRows[0].classList.contains("is-stale"));
  assert.match(codexRows[0].textContent, /antigo/);

  assert.equal(codexRows[1].dataset.quotaState, "expired");
  assert.ok(codexRows[1].classList.contains("is-expired"));
  assert.match(codexRows[1].textContent, /Renovada/);
  assert.match(codexRows[1].textContent, /aguardando leitura \(F5\)/);
  const expiredFill = codexRows[1].findAll((el) => el.classList.contains("quota-track"))[0].children[0];
  assert.equal(expiredFill.style.width, "0%");

  const staleNotice = codexCard.limits.findAll((el) => el.classList.contains("quota-stale"))[0];
  assert.ok(staleNotice, "stale notice should render");
  assert.match(staleNotice.textContent, /Desatualizada há 13 min/);
  assert.match(staleNotice.title, /F5/);

  // 3. Missing due to error (shows actionable next step + title)
  const errCard = makeCard("antigravity");
  ctx.renderQuota(errCard, { windows: [], error: "CLI não respondeu" });
  const errRow = errCard.limits.findAll((el) => el.classList.contains("quota-row"))[0];
  assert.equal(errRow.dataset.quotaState, "missing");
  assert.match(errRow.textContent, /sem dados/);
  assert.match(errRow.textContent, /CLI não respondeu/);
  assert.match(errRow.textContent, /F5|Contas/);
  const errFooterSpan = errRow.findAll((el) => el.classList.contains("quota-footer"))[0].children[0];
  assert.ok(errFooterSpan.title.includes("CLI não respondeu"));

  // 4. Missing because unconnected
  const emptyCard = makeCard("codex");
  ctx.renderQuota(emptyCard, { windows: [] });
  const emptyRow = emptyCard.limits.findAll((el) => el.classList.contains("quota-row"))[0];
  assert.equal(emptyRow.dataset.quotaState, "missing");
  assert.match(emptyRow.textContent, /sem dados/);
  assert.match(emptyRow.textContent, /Configurações › Contas/);
});

test("a warning stays on the card next to a current balance", () => {
  const now = Math.floor(Date.now() / 1000);
  const { ctx, makeCard } = createRenderContext(now);
  const card = makeCard("codex");
  const quota = { checked_at: now - 5, windows: [{ label: "5 HORAS", used_percent: 35, resets_at: now + 7200 }] };
  const notices = () => card.limits.findAll((el) => el.classList.contains("quota-stale")).map((el) => el.textContent);
  ctx.renderQuota(card, { ...quota, error: "Arquivo bloqueado" });
  assert.deepEqual(notices(), ["⚠ Arquivo bloqueado"]);
  assert.match(card.limits.textContent, /65% restante/);
  ctx.renderQuota(card, quota);
  assert.deepEqual(notices(), []);
  // What agents may still read is said next to the age of the reading, and without any reading.
  ctx.renderQuota(card, { ...quota, checked_at: now - 600, stale: true, error: "Consulta falhou", notice: "Arquivo bloqueado" });
  assert.equal(notices()[0], "⚠ Arquivo bloqueado");
  assert.match(notices()[1], /Desatualizada há 10 min/);
  ctx.renderQuota(card, { windows: [], error: "Consulta falhou", notice: "Arquivo bloqueado" });
  assert.deepEqual(notices(), ["⚠ Arquivo bloqueado"]);
  // The filters hide the windows, never what is wrong with them.
  ctx.hiddenWindows = { codex: ["five_hour"] };
  ctx.renderQuota(card, { ...quota, checked_at: now - 600, stale: true, notice: "Arquivo bloqueado" });
  assert.match(card.limits.textContent, /ocultas/);
  assert.equal(notices()[0], "⚠ Arquivo bloqueado");
  assert.match(notices()[1], /Desatualizada há 10 min/);
  ctx.renderQuota(card, { ...quota, error: "Custo sem resposta" });
  assert.deepEqual(notices(), ["⚠ Custo sem resposta"]);
});

test("a clickable row says its reading, and says the detail once opened", () => {
  const now = Math.floor(Date.now() / 1000);
  const { ctx, makeCard } = createRenderContext(now);
  const card = makeCard("codex");
  ctx.renderQuota(card, { checked_at: now - 900, stale: true, windows: [{ label: "5 HORAS", used_percent: 35, resets_at: now + 7200 }] });
  const row = card.limits.findAll((el) => el.getAttribute("role") === "button")[0];
  assert.match(row.getAttribute("aria-label"), /5 HORAS antigo 35%, 65% restante, renova em/);
  assert.equal(row.getAttribute("aria-pressed"), "false");
  row.listeners.click[0]();
  assert.match(row.getAttribute("aria-label"), /leitura antiga, sem previsão/);
  assert.equal(row.getAttribute("aria-pressed"), "true");
  assert.doesNotMatch(card.limits.textContent, /Neste ritmo/);
});

test("an API cost at 100% is never called exhausted", () => {
  const now = Math.floor(Date.now() / 1000);
  const { ctx, makeCard } = createRenderContext(now);
  const card = makeCard("openrouter");
  ctx.renderQuota(card, { checked_at: now, windows: [{ label: "Consumo API", amount: "US$ 10 de US$ 10", used_percent: 100, resets_at: null }] });
  assert.doesNotMatch(card.limits.textContent, /esgotada/i);
  assert.match(card.limits.textContent, /US\$ 10 de US\$ 10/);
});

test("actionableQuotaError always gives a concrete next step per provider", () => {
  const { ctx } = createRenderContext(1_800_000_000);
  assert.match(ctx.actionableQuotaError("codex", "Limites locais indisponíveis"), /F5|Contas/);
  assert.match(ctx.actionableQuotaError("openrouter", "O login do OpenRouter venceu ou foi revogado"), /Reconecte.*Contas/);
  assert.match(ctx.actionableQuotaError("openrouter", "Não foi possível falar com o OpenRouter"), /F5.*Contas/);
  assert.match(ctx.actionableQuotaError("magnific", "Integração Magnific pausada"), /Contas/);
});

test("WCAG 2.2 AA contrast ratios, minimum 11px active typography, and accessible controls are enforced", () => {
  // Low-contrast #46506a (2.47:1) must not remain in ui/loft.js
  assert.doesNotMatch(loftSource, /#46506a/i);

  // Key text pairs >= 4.5:1 on card/dialog background #050a10
  assert.ok(contrastRatio("#050a10", "#9aa7be") >= 4.5);
  assert.ok(contrastRatio("#050a10", "#ff7a8a") >= 4.5);
  assert.ok(contrastRatio("#050a10", "#ffbd60") >= 4.5);
  assert.ok(contrastRatio("#050a10", "#9ee8d8") >= 4.5);
  // Key UI component borders >= 3.0:1 on #050a10
  assert.ok(contrastRatio("#050a10", "#4e607d") >= 3.0);
  assert.ok(contrastRatio("#050a10", "#4e6282") >= 3.0);
  assert.ok(contrastRatio("#050a10", "#596c8a") >= 3.0);

  // Active selectors in styles.css use >= 11px fonts on cards and >= 12px in settings/account dialogs
  for (const selector of [
    /\.brand \.eyebrow\s*\{[^}]*11px/,
    /\.panel-clock\s*\{[^}]*11px/,
    /\.quota-heading \.quota-used small\s*\{[^}]*11px/,
    /\.quota-footer\s*\{[^}]*11px/,
    /\.quota-stale\s*\{[^}]*font-size:\s*11px/,
    /\.settings-tabs \[role="tab"\]\s*\{[^}]*1[23]px/,
    /\.setting-label small\s*\{[^}]*12px/,
    /\.settings-note\s*\{[^}]*12px/,
    /\.settings-status\s*\{[^}]*font-size:\s*12px/,
    /\.connection-status-pill\s*\{[^}]*12px/,
    /\.connection-billing-badge\s*\{[^}]*12px/,
  ]) {
    assert.match(stylesSource, selector);
  }

  // Click targets >= 24px
  assert.match(stylesSource, /\.switch\s*\{[^}]*height:\s*24px/);
  assert.match(stylesSource, /\.provider-group-picker button\s*\{[^}]*width:\s*24px;\s*height:\s*24px/);
  assert.match(stylesSource, /\.category-cycle button\s*\{[^}]*min-width:\s*24px;\s*min-height:\s*24px/);
  assert.match(stylesSource, /\.classic-dots\s*\{[^}]*min-height:\s*24px/);
  assert.match(stylesSource, /@media \(max-width: 460px\)[\s\S]*?\.panel-action\s*\{[^}]*width:\s*24px;\s*height:\s*24px/);

  // Accessibility media queries, focus ring, and responsive breakpoints
  assert.match(stylesSource, /@media \(prefers-reduced-motion: reduce\)/);
  assert.match(stylesSource, /@media \(forced-colors: active\)/);
  assert.match(stylesSource, /:focus-visible\s*\{[^}]*outline:/);
  assert.match(stylesSource, /@media \(max-width: 680px\)/);
  assert.match(stylesSource, /@media \(max-width: 460px\)[\s\S]*?\.providers[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)/);

  // Live regions and header title in index.html
  assert.match(htmlSource, /id="connections-status"[^>]*role="status"/);
  assert.match(htmlSource, /id="welcome-status"[^>]*role="status"/);
  assert.match(htmlSource, /<h1 title="QuotaDesk">/);
});

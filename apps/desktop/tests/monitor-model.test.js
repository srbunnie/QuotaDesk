import test from "node:test";
import assert from "node:assert/strict";
import { createAnswerOrder, buildMonitorModel, buildQuotaRows, formatTemperature, isSettingsPageVisible, isUsableOffice, parseCoordinates, quotaDetailText, transitionPanelState } from "../ui/monitor-model.js";

const providers = [
  { id: "codex", label: "Codex" },
  { id: "claude", label: "Claude" },
  { id: "magnific", label: "Magnific", category: "creativos", categoryLabel: "Criativos" },
  { id: "higgsfield", label: "Higgsfield", category: "creativos", categoryLabel: "Criativos" },
  { id: "figma", label: "Figma" },
];

test("applies saved order, visibility, and recovers when every provider is hidden", () => {
  const model = buildMonitorModel(providers, {
    provider_order: ["figma", "codex", "claude"],
    visible_providers: ["claude", "figma"],
  }, 3);
  assert.deepEqual(model.visibleProviders.map((item) => item.id), ["figma", "claude"]);

  const recovered = buildMonitorModel(providers, { visible_providers: [] }, 3);
  assert.deepEqual(recovered.visibleProviders.map((item) => item.id), ["codex", "claude", "category:creativos", "figma"]);
});

test("collapses configured categories and cycles only present category members", () => {
  const model = buildMonitorModel(providers, {
    category_members: { creativos: "higgsfield" },
  }, 3);
  const creative = model.visibleProviders.find((item) => item.category === "creativos");
  assert.equal(model.visibleProviders.filter((item) => item.category === "creativos").length, 1);
  assert.equal(creative.selectedMember.id, "higgsfield");
  assert.deepEqual(creative.memberIds, ["magnific", "higgsfield"]);
  assert.equal(model.cycleCategoryMember(creative.id, 1).id, "magnific");
});

test("keeps the category card and seat when only one category provider is available", () => {
  const model = buildMonitorModel(providers.filter((provider) => provider.id !== "higgsfield"), {}, 3);
  const creative = model.selected[2];
  assert.equal(creative.id, "category:creativos");
  assert.equal(creative.label, "Criativos");
  assert.equal(creative.selectedMember.id, "magnific");
});

test("keeps room pages bounded and selects cards and rooms from the same page", () => {
  const model = buildMonitorModel(providers, { page: 2 }, 2);
  assert.equal(model.pageCount, 2);
  assert.deepEqual(model.selected.map((item) => item.id), ["category:creativos", "figma"]);
  assert.equal(buildMonitorModel(providers, { page: 99 }, 2).page, 2);
  assert.equal(buildMonitorModel(providers, { page: -4 }, 2).page, 1);
});

test("slides one room at a time when sliding viewport is enabled with 4 providers", () => {
  const step1 = buildMonitorModel(providers, { page: 1, sliding: true }, 3);
  assert.equal(step1.pageCount, 2);
  assert.deepEqual(step1.selected.map((item) => item.id), ["codex", "claude", "category:creativos"]);

  const step2 = buildMonitorModel(providers, { page: 2, sliding: true }, 3);
  assert.equal(step2.page, 2);
  assert.deepEqual(step2.selected.map((item) => item.id), ["claude", "category:creativos", "figma"]);
});

test("builds two real subscription rows with remaining and reset values", () => {
  const rows = buildQuotaRows({ windows: [
    { label: "5 horas", used_percent: 25.4, resets_at: 1_900_000_000 },
    { label: "Semanal", used_percent: 0, resets_at: null },
  ] }, "codex", 1_800_000_000);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].status, "available");
  assert.equal(rows[0].remainingPercent, 74.6);
  assert.equal(rows[0].resetAt, 1_900_000_000);
  assert.equal(rows[1].usedPercent, 0);
  assert.equal(rows[1].resetHint, "Renovação indisponível");
  assert.match(rows[0].detailText, /Nesse ritmo|Ritmo indisponível/);
  assert.equal(rows[1].detailText, "Renovação indisponível");
});

test("preserves credit amount, stale state, and partial rows", () => {
  const rows = buildQuotaRows({ stale: true, windows: [
    { label: "Créditos", used_percent: 100, amount: "0 de 100 créditos" },
  ] }, "magnific");
  assert.equal(rows.length, 1);
  assert.equal(rows[0].status, "stale");
  assert.equal(rows[0].amount, "0 de 100 créditos");
  assert.equal(rows[0].remainingPercent, 0);
});

test("returns explicit missing, error, and expired states without turning unknown into zero", () => {
  const missing = buildQuotaRows({ windows: [] }, "claude");
  assert.equal(missing[0].status, "missing");
  assert.equal(missing[0].usedPercent, null);
  assert.equal(missing[0].remainingPercent, null);
  assert.equal(missing[0].resetHint, "Conecte uma conta para consultar");
  assert.equal(buildQuotaRows({ windows: [], error: "Histórico local não encontrado" }, "claude")[0].message,
    "Histórico local não encontrado");
  const expired = buildQuotaRows({ windows: [{ label: "5 horas", used_percent: 87, resets_at: 1_700_000_000 }] }, "codex", 1_800_000_000);
  assert.equal(expired[0].status, "expired");
  assert.equal(expired[0].usedPercent, 87);
});

test("quota details handle absent, newly started, and expired reset windows", () => {
  assert.equal(quotaDetailText({ status: "missing", message: "Sem histórico" }), "Sem histórico");
  assert.equal(quotaDetailText({ status: "available", label: "5 horas", usedPercent: 20, resetAt: 1_800_017_900 }, 1_800_000_000),
    "Ritmo indisponível · janela recém-iniciada");
  assert.equal(quotaDetailText({ status: "expired", label: "5 horas", usedPercent: 20, resetAt: 1_700_000_000 }, 1_800_000_000),
    "Renovação pendente · aguardando uma nova leitura");
  // The same window predicts its end when current and never when the reading is old.
  const row = { label: "5 horas", usedPercent: 20, resetAt: 1_800_007_200 };
  assert.match(quotaDetailText({ ...row, status: "available" }, 1_800_000_000), /Neste ritmo, sobram/);
  assert.equal(quotaDetailText({ ...row, status: "stale" }, 1_800_000_000),
    "Renova em 2h 00min · leitura antiga, sem previsão");
});

test("panel controls change only their own state and hide/show preserve preferences", () => {
  const initial = { compact: false, pinned: true, positionLocked: false, visible: true };
  assert.deepEqual(transitionPanelState(initial, "toggle-compact"), { ...initial, compact: true });
  assert.deepEqual(transitionPanelState(initial, "toggle-position-lock"), { ...initial, positionLocked: true });
  const hidden = transitionPanelState(initial, "hide");
  assert.deepEqual(transitionPanelState(hidden, "show"), initial);
  assert.deepEqual(transitionPanelState(initial, "unknown-action"), initial);
});

test("settings tabs expose only the controls assigned to the selected tab", () => {
  assert.equal(isSettingsPageVisible("geral", "geral"), true);
  assert.equal(isSettingsPageVisible("monitores", "geral"), false);
  assert.equal(isSettingsPageVisible("conexoes", "conexoes"), true);
  assert.equal(isSettingsPageVisible("ferramentas", "ferramentas"), false);
  assert.equal(isSettingsPageVisible("sobre", "sobre"), true);
  assert.equal(isSettingsPageVisible("desconhecida", "desconhecida"), false);
});

test("weather place accepts typed coordinates anywhere on the planet", () => {
  assert.deepEqual(parseCoordinates("-23.55, -46.63"), { latitude: -23.55, longitude: -46.63 });
  assert.deepEqual(parseCoordinates("64,15; -21,94"), { latitude: 64.15, longitude: -21.94 });
  assert.deepEqual(parseCoordinates("35.68 139.69"), { latitude: 35.68, longitude: 139.69 });
  assert.equal(parseCoordinates("Lisboa"), null);
  assert.equal(parseCoordinates("95, 10"), null);
  assert.equal(parseCoordinates("10, 190"), null);
});

test("temperature follows the chosen unit without inventing a value", () => {
  assert.equal(formatTemperature(22.4, "c"), "22°C");
  assert.equal(formatTemperature(22.4, "f"), "72°F");
  assert.equal(formatTemperature(-40, "f"), "-40°F");
  assert.equal(formatTemperature(null, "c"), "--°C");
});

test("a damaged scene file is refused even when it is valid JSON", () => {
  const room = { id: "codex", room: [0, 363], screen: [230, 77.8, 73.2, 50.5] };
  const good = { height: 224, floorY: 206, providers: [room, { id: "claude", room: [363, 363] }] };
  assert.equal(isUsableOffice(good), true);
  for (const bad of [null, [], {}, { ...good, height: "224" }, { ...good, providers: null }, { ...good, providers: [room] },
    { ...good, providers: [room, {}] }, { ...good, providers: [room, null] }, { ...good, providers: [room, { room: [363] }] },
    { ...good, providers: [room, { room: [363, 363], screen: [1] }] }]) {
    assert.equal(isUsableOffice(bad), false, JSON.stringify(bad));
  }
});

test("an answer that left the app earlier never replaces a later one, whatever the order of the questions", () => {
  const order = createAnswerOrder();
  // Without numbers, the last question wins.
  const [first, second] = [order.ask("codex"), order.ask("codex")];
  assert.equal(second(), "show");
  assert.equal(first(), "old");
  // A long reading asked first ends with the new number; the quick answer had the old one.
  const [long, quick] = [order.ask("codex"), order.ask("codex")];
  assert.equal(quick(5), "show");
  assert.equal(long(6), "show");
  // The same two answers, delivered the other way round.
  const [longer, quicker] = [order.ask("codex"), order.ask("codex")];
  assert.equal(longer(8), "show");
  assert.equal(quicker(7), "old");
  // An old question that failed says nothing about what came after it; a new failure counts.
  const failed = order.ask("codex");
  assert.equal(order.ask("codex")(9), "show");
  assert.equal(failed(), "old");
  // An answer asked before the failure may be from before it too: it only counts once confirmed.
  const late = order.ask("codex");
  assert.equal(order.ask("codex")(), "show");
  assert.equal(late(10), "confirm");
  assert.equal(late(8), "old");
  assert.equal(order.ask("codex")(11), "show");
  const beforeAnything = order.ask("figma");
  assert.equal(order.ask("figma")(), "show");
  assert.equal(beforeAnything(12), "confirm");
  // Each provider has its own order.
  assert.equal(order.ask("claude")(1), "show");
});

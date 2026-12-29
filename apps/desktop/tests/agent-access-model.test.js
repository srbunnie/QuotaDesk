import assert from "node:assert/strict";
import test from "node:test";
import {
  buildAgentAccessView,
  codexLinkPrompt,
  describeAgentRoute,
  formatAgentMcpConfig,
  formatAgentRouteValue,
} from "../ui/agent-access-model.js";

const now = new Date(2026, 11, 28, 16, 0);
const at = (day, hour, minute) => new Date(2026, 11, day, hour, minute).toISOString();
const expires_at = at(28, 16, 5);
const percent = (window, state, remaining = null, observed_at = null) => ({ window, state, remaining, unit: "percent", observed_at, expires_at });
const balance = (state, remaining = null) => ({ window: "balance", state, remaining, unit: "usd", expires_at });
const value = (limits, options) => formatAgentRouteValue({ id: "codex:local", limits }, { now, ...options });

test("each route has a plain name, with the nickname only when it is not the default", () => {
  for (const [id, name] of [
    ["codex:local", "Codex"],
    ["claude:local", "Claude"],
    ["antigravity:local/gemini", "Antigravity · Gemini"],
    ["antigravity:local/claude-gpt", "Antigravity · Claude e GPT"],
    ["openrouter:local", "OpenRouter"],
    ["codex:trabalho", "Codex (trabalho)"],
    ["antigravity:equipe/claude-gpt", "Antigravity · Claude e GPT (equipe)"],
    ["outra:local", "outra"],
    ["outra:casa/extra", "outra · extra (casa)"],
  ]) assert.equal(describeAgentRoute(id).name, name, id);
});

test("only current numbers are shown, rounded down", () => {
  assert.equal(value([percent("5h", "fresh", 68.9), percent("7d", "fresh", 95.4)]), "5 h 68% · semana 95%");
  assert.equal(value([percent("5h", "fresh", 0.9), percent("7d", "fresh", 100)]), "5 h 0% · semana 100%");
  assert.equal(value([balance("fresh", 12.34)]), "US$\u00a012,34");
  assert.equal(value([balance("fresh", 0)]), "US$\u00a00,00");
  assert.equal(value([percent("5h", "fresh", 68), percent("7d", "unavailable")]), "5 h 68% · semana sem leitura");
  assert.equal(value([percent("5h", "stale", 40, at(28, 14, 32)), percent("7d", "fresh", 95)]), "5 h sem leitura · semana 95%");
});

test("a number still on the page is not shown after it expires", () => {
  const read = (window, expires) => ({ ...percent(window, "fresh", 68, at(28, 15, 58)), expires_at: expires });
  assert.equal(value([read("5h", at(28, 16, 0)), read("7d", at(28, 16, 1))]), "5 h sem leitura · semana 68%");
  for (const expired of [at(28, 16, 0), at(28, 15, 59), null, undefined, "sem data"]) {
    assert.equal(value([read("5h", expired), read("7d", expired)]), "Última leitura às 15:58", String(expired));
  }
});

test("without a current number the row says why", () => {
  const stale = (...observed) => observed.map((when, index) => percent(index ? "7d" : "5h", "stale", 68, when));
  assert.equal(value(stale(at(28, 14, 32), at(28, 14, 32))), "Última leitura às 14:32");
  assert.equal(value(stale(at(27, 9, 5), at(27, 14, 32))), "Última leitura em 27/12 às 14:32");
  assert.equal(value([percent("5h", "disabled")]), "Não conectada");
  assert.equal(value([balance("ambiguous")]), "Mais de uma conta ligada");
  for (const state of ["unavailable", "unknown"]) {
    assert.equal(value([percent("5h", state)], { reading: true }), "Lendo…");
    assert.equal(value([percent("5h", state)]), "Sem leitura");
  }
});

test("anything unexpected is no reading, never a number", () => {
  for (const limits of [
    [],
    null,
    [null],
    [percent("5h", "future_state", 50)],
    [percent("5h", "fresh")],
    [percent("5h", "fresh", Number.NaN)],
    [percent("5h", "fresh", "68")],
    [percent("5h", "fresh", -1)],
    [percent("5h", "fresh", 101)],
    [balance("fresh", -5)],
    [{ ...percent("5h", "fresh", 68), unit: "tokens" }],
    [percent("5h", "stale", 50, "sem data")],
    [percent("5h", "stale", 50)],
  ]) assert.equal(value(limits, { reading: limits?.[0]?.state === "future_state" }), "Sem leitura", JSON.stringify(limits));
  assert.equal(formatAgentRouteValue(null), "Sem leitura");
});

test("the section follows what the app reports", () => {
  const routes = ["extra:local", "openrouter:local", "antigravity:local/claude-gpt", "claude:local", "antigravity:local/gemini", "codex:trabalho"]
    .map((id) => ({ id, limits: [percent("5h", "unavailable")] }));
  const access = { enabled: true, cliPath: "C:\\QuotaDesk\\quotadesk-cli.exe", codex: "linked", projection: { collector: "active", routes } };
  const view = buildAgentAccessView(access, { now });
  assert.deepEqual(view.routes.map((route) => route.id),
    ["codex:trabalho", "claude:local", "antigravity:local/gemini", "antigravity:local/claude-gpt", "openrouter:local", "extra:local"]);
  assert.equal(view.blocked, false);
  assert.match(view.connectDescription, /^Copie a configuração MCP/);

  // Right after a change the first reading is still on its way; only for Codex when only it changed.
  const values = (options) => buildAgentAccessView(access, { now, ...options }).routes.slice(0, 2).map((route) => route.value);
  assert.deepEqual(values({ readingUntilAll: now.getTime() + 1 }), ["Lendo…", "Lendo…"]);
  assert.deepEqual(values({ readingUntilCodex: now.getTime() + 1 }), ["Lendo…", "Sem leitura"]);
  assert.deepEqual(values({ readingUntilAll: now.getTime() }), ["Sem leitura", "Sem leitura"]);

  for (const projection of [null, undefined, { collector: "inactive", routes }]) {
    const blocked = buildAgentAccessView({ ...access, projection }, { now, readingUntilAll: now.getTime() + 1 });
    assert.equal(blocked.blocked, true);
    assert.ok(blocked.routes.every((route) => route.value === "Sem leitura"));
  }
  for (const off of [null, undefined, { ...access, enabled: false }]) {
    const { enabled, blocked, routes: shown } = buildAgentAccessView(off, { now });
    assert.deepEqual({ enabled, blocked, shown }, { enabled: false, blocked: false, shown: [] });
  }
  assert.match(buildAgentAccessView({ ...access, cliPath: null }).connectDescription, /Instale o QuotaDesk de novo/);
});

test("the Codex row asks to link the account in use, and no other row does", () => {
  assert.equal(codexLinkPrompt("linked"), null);
  assert.equal(codexLinkPrompt("notNeeded"), null);
  const limits = [percent("5h", "fresh", 80)];
  const rows = (codex) => buildAgentAccessView({
    enabled: true, codex, projection: { collector: "active", routes: [{ id: "codex:local", limits }, { id: "claude:local", limits }] },
  }, { now }).routes.map(({ value: shown, linkLabel }) => [shown, linkLabel]);
  assert.deepEqual(rows("different"), [["A conta em uso não é a vinculada", "Vincular esta conta"], ["5 h 80%", null]]);
  assert.deepEqual(rows("missing"), [["Conta ainda não vinculada", "Vincular"], ["5 h 80%", null]]);
  assert.deepEqual(rows("noSubscription"), [["Entre no Codex com sua conta do ChatGPT", null], ["5 h 80%", null]]);
  assert.deepEqual(rows("linked"), [["5 h 80%", null], ["5 h 80%", null]]);
});

test("the copied configuration keeps the path intact", () => {
  const command = "C:\\Program Files\\QuotaDesk\\Usuários\\quotadesk-cli.exe";
  const text = formatAgentMcpConfig(command);
  assert.ok(text.includes('\n  "mcpServers"') && text.includes("C:\\\\Program Files\\\\QuotaDesk\\\\Usuários"));
  assert.deepEqual(JSON.parse(text), { mcpServers: { quotadesk: { command, args: ["mcp", "--stdio"] } } });
});

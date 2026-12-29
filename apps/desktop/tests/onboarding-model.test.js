import assert from "node:assert/strict";
import test from "node:test";
import {
  accountReading,
  accountRowState,
  buildOnboardingItems,
  editorFieldState,
  normalizeLocalToolsDetection,
  onboardingNextAction,
  onboardingPrimaryLabel,
  sanitizeUserError,
} from "../ui/onboarding-model.js";

test("normalizeLocalToolsDetection handles found, missing, empty, and failed responses", () => {
  const mixed = normalizeLocalToolsDetection([
    { id: "claude", found: true },
    { id: "codex", found: false },
    { id: "antigravity", found: true },
  ]);
  assert.equal(mixed.get("claude"), true);
  assert.equal(mixed.get("codex"), false);
  assert.equal(mixed.get("antigravity"), true);

  for (const bad of [null, undefined, [], {}, "error"]) {
    const unknown = normalizeLocalToolsDetection(bad);
    assert.equal(unknown.get("claude"), null);
    assert.equal(unknown.get("codex"), null);
    assert.equal(unknown.get("antigravity"), null);
  }
});

test("buildOnboardingItems sets check defaults, detection states, guide links, and connected status", () => {
  const detection = normalizeLocalToolsDetection([
    { id: "claude", found: true },
    { id: "codex", found: false },
    { id: "antigravity", found: true },
  ]);
  const items = buildOnboardingItems({
    catalog: [
      { id: "claude", label: "Claude", options: [{ id: "subscription", label: "Assinatura Claude", billingMode: "subscription" }] },
      { id: "codex", label: "Codex", options: [{ id: "subscription", label: "Assinatura Codex", billingMode: "subscription" }] },
      { id: "antigravity", label: "Antigravity", options: [{ id: "subscription", label: "Assinatura Google", billingMode: "subscription" }] },
      { id: "openrouter", label: "OpenRouter", options: [{ id: "credits", label: "Créditos", billingMode: "credits" }] },
    ],
    connections: [
      { id: "c1", providerId: "antigravity", optionId: "subscription", enabled: true },
    ],
    detection,
  });

  const byId = Object.fromEntries(items.map((item) => [item.id, item]));
  assert.equal(byId.claude.defaultChecked, true);
  assert.equal(byId.claude.statusText, "Encontrado neste computador");
  assert.equal(byId.claude.showGuide, false);

  assert.equal(byId.codex.defaultChecked, false);
  assert.equal(byId.codex.statusText, "Não encontrado neste computador");
  assert.equal(byId.codex.showGuide, true);

  assert.equal(byId.antigravity.alreadyConnected, true);
  assert.equal(byId.antigravity.defaultChecked, true);
  assert.equal(byId.antigravity.statusText, "Já conectada");

  assert.equal(byId.openrouter.defaultChecked, false);
  assert.equal(byId.openrouter.statusText, "Pede login no navegador");
});

test("buildOnboardingItems leaves local tools unchecked when detection failed", () => {
  const items = buildOnboardingItems({ detection: normalizeLocalToolsDetection([]) });
  for (const id of ["claude", "codex", "antigravity"]) {
    const item = items.find((entry) => entry.id === id);
    assert.equal(item.defaultChecked, false);
    assert.equal(item.statusText, "Não foi possível conferir");
    assert.equal(item.showGuide, false);
  }
});

test("onboardingPrimaryLabel reflects zero, singular, and plural selection counts", () => {
  assert.equal(onboardingPrimaryLabel(0), "Selecione ao menos uma");
  assert.equal(onboardingPrimaryLabel(1), "Conectar 1 ferramenta");
  assert.equal(onboardingPrimaryLabel(3), "Conectar 3 ferramentas");
});

test("onboardingNextAction picks one useful recovery action per failure mode", () => {
  assert.deepEqual(
    onboardingNextAction({ id: "claude", kind: "local", detected: false, setup: "install" }),
    { kind: "update_install", label: "Atualizar instalação" },
  );
  assert.deepEqual(
    onboardingNextAction({ id: "claude", kind: "local", detected: true, setup: "update" }),
    { kind: "update_install", label: "Atualizar instalação" },
  );
  assert.deepEqual(
    onboardingNextAction({ id: "claude", kind: "local", detected: true }),
    { kind: "retry", label: "Tentar de novo" },
  );
  assert.deepEqual(
    onboardingNextAction({ id: "claude", kind: "local", detected: false }),
    { kind: "open_guide", label: "Ver guia" },
  );
  assert.deepEqual(
    onboardingNextAction({ id: "codex", kind: "local", detected: false }),
    { kind: "open_guide", label: "Ver guia" },
  );
  assert.deepEqual(
    onboardingNextAction({ id: "openrouter", kind: "browser", detected: null }),
    { kind: "browser_login", label: "Entrar no navegador" },
  );
});

test("sanitizeUserError strips raw JS runtime errors and preserves Portuguese backend messages", () => {
  const fb = "Não foi possível concluir agora.";
  assert.equal(sanitizeUserError(new TypeError("monitors is not iterable"), fb), fb);
  assert.equal(sanitizeUserError("undefined", fb), fb);
  assert.equal(sanitizeUserError("TypeError: Cannot read properties of null", fb), fb);
  assert.equal(sanitizeUserError("5 horas: 35% usado", fb), "5 horas: 35% usado");
  assert.equal(sanitizeUserError("A conta B não respondeu", fb), "A conta B não respondeu");
});

test("editorFieldState shows only method-specific fields and plain-Portuguese labels", () => {
  const sub = editorFieldState({
    providerId: "claude",
    providerLabel: "Claude",
    option: { id: "subscription", billingMode: "subscription", requiresCredential: false },
  });
  assert.equal(sub.showWorkspace, false);
  assert.equal(sub.showSecret, false);
  assert.equal(sub.primaryLabel, "Salvar conta");

  const api = editorFieldState({
    providerId: "claude",
    providerLabel: "Claude",
    option: { id: "api", billingMode: "token_metered", requiresCredential: true },
  });
  assert.equal(api.showWorkspace, true);
  assert.equal(api.showSecret, true);
  assert.equal(api.guideLabel, "Como obter a chave");

  const or = editorFieldState({
    providerId: "openrouter",
    providerLabel: "OpenRouter",
    option: { id: "credits", billingMode: "credits", requiresCredential: false },
  });
  assert.equal(or.showWorkspace, false);
  assert.equal(or.showSecret, false);
  assert.equal(or.primaryLabel, "Entrar com OpenRouter no navegador");
  assert.doesNotMatch(or.description + or.hint, /\b(OAuth|MCP)\b/i);
});

test("accountRowState enforces one primary action and paused Magnific handling", () => {
  const paused = accountRowState({
    connection: { id: "m", providerId: "magnific", optionId: "credits", enabled: true },
    option: null,
  });
  assert.equal(paused.paused, true);
  assert.equal(paused.pillText, "Pausada");
  assert.equal(paused.stateSummary, "Conexão pausada");
  assert.equal(paused.primaryAction.kind, "remove");
  assert.equal(paused.hasMoreMenu, false);

  const active = accountRowState({
    connection: { id: "c", providerId: "codex", optionId: "subscription", enabled: true },
    option: { id: "subscription" },
    readingState: "live",
  });
  assert.equal(active.primaryAction.label, "Verificar agora");
  assert.equal(active.hasMoreMenu, true);

  const needsLogin = accountRowState({
    connection: { id: "o", providerId: "openrouter", optionId: "credits", enabled: true, hasSecret: false },
    option: { id: "credits" },
  });
  assert.equal(needsLogin.primaryAction.label, "Conectar");
});

test("only a login that stopped working asks for another one", () => {
  const connection = { id: "o", providerId: "openrouter", optionId: "credits", enabled: true, hasSecret: true };
  for (const readingState of ["stale", "offline"]) {
    const expired = accountRowState({ connection, option: { id: "credits" }, readingState, setup: "signIn" });
    assert.equal(expired.pillText, "Login vencido");
    assert.deepEqual(expired.primaryAction, { kind: "reconnect", label: "Reconectar" });
    const failed = accountRowState({ connection, option: { id: "credits" }, readingState });
    assert.equal(failed.primaryAction.kind, "verify");
  }
});

test("Claude subscription with setup shows Atualizar instalação as primary action in Contas", () => {
  const claudeSub = { id: "c", providerId: "claude", optionId: "subscription", enabled: true };
  for (const setup of ["install", "update"]) {
    const offline = accountRowState({ connection: claudeSub, option: { id: "subscription" }, readingState: "offline", setup });
    assert.deepEqual(offline.primaryAction, { kind: "update_install", label: "Atualizar instalação" });
    const stale = accountRowState({ connection: claudeSub, option: { id: "subscription" }, readingState: "stale", setup });
    assert.deepEqual(stale.primaryAction, { kind: "update_install", label: "Atualizar instalação" });
  }
  const live = accountRowState({ connection: claudeSub, option: { id: "subscription" }, readingState: "live", setup: "update" });
  assert.equal(live.primaryAction.kind, "verify");

  const claudeApi = { id: "a", providerId: "claude", optionId: "api", enabled: true, hasSecret: true };
  const apiOffline = accountRowState({ connection: claudeApi, option: { id: "api" }, readingState: "offline", setup: "update" });
  assert.equal(apiOffline.primaryAction.kind, "verify");

  const fallback = accountReading(claudeSub, { windows: [], error: "Atualize o Claude Code", setup: "update" });
  assert.equal(fallback.setup, "update");
});

test("an old reading is shown as an old one, not as a broken account", () => {
  const connection = { enabled: true, optionId: "subscription" };
  const state = accountRowState({ connection, option: {}, readingState: "stale" });
  assert.equal(state.pillText, "Desatualizada");
  assert.equal(state.primaryAction.kind, "verify");
});

test("the assistant looks only at the method it offers", () => {
  const catalog = [{ id: "claude", options: [{ id: "subscription" }, { id: "api" }] }];
  const api = { id: "a", providerId: "claude", optionId: "api", enabled: true, hasSecret: true };
  const claude = (connections) => buildOnboardingItems({ catalog, connections }).find((item) => item.id === "claude");
  assert.equal(claude([api]).alreadyConnected, false);
  assert.equal(claude([api]).existingConnection, null);
  const plan = { id: "s", providerId: "claude", optionId: "subscription", enabled: true };
  assert.equal(claude([api, plan]).existingConnection, plan);
});

test("each Claude account has its own reading", () => {
  const plan = { windows: [{ label: "5 horas" }], checked_at: 10 };
  const card = { windows: [...plan.windows, { label: "Custo da API" }], stale: true, subscription: plan };
  assert.equal(accountReading({ providerId: "claude", optionId: "subscription" }, card), plan);
  const api = { id: "chave-a", providerId: "claude", optionId: "api" };
  assert.equal(accountReading(api, card), null);
  const cost = { windows: [{ label: "Custo da API" }] };
  assert.equal(accountReading(api, { ...card, accounts: { "chave-a": cost } }), cost);
  // One account that works says nothing about the other.
  const credits = (id) => ({ id, providerId: "openrouter", optionId: "credits" });
  const both = { windows: [{ label: "Conta A · Créditos" }], accounts: { a: cost, b: { windows: [], error: "falhou" } } };
  assert.equal(accountReading(credits("a"), both), cost);
  assert.equal(accountReading(credits("b"), both).error, "falhou");
  assert.equal(accountReading(credits("c"), both), null);
  // Without the subscription's own reading, the cost never stands in for it.
  const only = accountReading({ providerId: "claude", optionId: "subscription" }, { windows: [{ label: "Custo da API" }] });
  assert.deepEqual(only.windows, []);
  assert.equal(accountReading({ providerId: "codex", optionId: "subscription" }, card), card);
  assert.equal(accountReading({ providerId: "codex", optionId: "subscription" }, undefined), null);
});

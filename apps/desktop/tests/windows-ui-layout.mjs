// Opens the panel in Edge with synthetic readings and checks what is actually drawn: text that
// says a balance is old, nothing cut off or overlapping, 12px minimum in onboarding/settings
// dialogs, 24px minimum targets, pinned dialog footers, and high contrast colors in effect.
import { createServer } from "node:http";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../ui/", import.meta.url));
const SCENARIOS = {
  mixed: { w: 888, h: 494, data: "mixed" },
  old: { w: 888, h: 494, data: "old" },
  oldTwo: { w: 600, h: 494, data: "old", prefs: { visible_providers: ["codex", "claude"] } },
  narrow: { w: 340, h: 350, data: "mixed" },
  retroOld: { w: 888, h: 610, data: "old", prefs: { scene_mode: "retro" } },
  retroRenewed: { w: 888, h: 610, data: "renewed", prefs: { scene_mode: "retro" } },
  notice: { w: 888, h: 494, data: "notice" },
  retroNotice: { w: 888, h: 610, data: "notice", prefs: { scene_mode: "retro" } },
  connections: { w: 340, h: 494, data: "mixed", dialog: "accounts-locked" },
  noScene: { w: 888, h: 494, data: "mixed", brokenScene: true },
};
const DIALOG_SCENARIOS = {
  welcome1_888: { w: 888, h: 494, data: "mixed", empty: true, dialog: "welcome1" },
  welcome1_600: { w: 600, h: 494, data: "mixed", empty: true, dialog: "welcome1" },
  welcome1_340: { w: 340, h: 494, data: "mixed", empty: true, dialog: "welcome1" },
  welcome2_888: { w: 888, h: 494, data: "mixed", empty: true, dialog: "welcome2" },
  welcome3_888: { w: 888, h: 494, data: "mixed", empty: true, dialog: "welcome3" },
  welcome3_340: { w: 340, h: 494, data: "mixed", empty: true, dialog: "welcome3" },
  welcome1_scale12: { w: 740, h: 412, data: "mixed", empty: true, dialog: "welcome1" },
  settings_contas_888: { w: 888, h: 494, data: "mixed", dialog: "tab:conexoes" },
  settings_contas_600: { w: 600, h: 494, data: "mixed", dialog: "tab:conexoes" },
  settings_contas_340: { w: 340, h: 494, data: "mixed", dialog: "tab:conexoes" },
  settings_contas_scale12: { w: 740, h: 412, data: "mixed", dialog: "tab:conexoes" },
  settings_cartoes_888: { w: 888, h: 494, data: "mixed", dialog: "tab:cartoes" },
  settings_aparencia_888: { w: 888, h: 494, data: "mixed", dialog: "tab:aparencia" },
  settings_janela_888: { w: 888, h: 494, data: "mixed", dialog: "tab:geral" },
  settings_janela_340: { w: 340, h: 494, data: "mixed", dialog: "tab:geral" },
  settings_usb_888: { w: 888, h: 494, data: "mixed", dialog: "tab:tela-usb" },
  settings_avisos_888: { w: 888, h: 494, data: "mixed", dialog: "tab:avisos" },
  settings_sobre_888: { w: 888, h: 494, data: "mixed", dialog: "tab:sobre" },
  editor_888: { w: 888, h: 494, data: "mixed", dialog: "editor" },
  editor_340: { w: 340, h: 494, data: "mixed", dialog: "editor" },
};
const CONTRAST = { contrast: { w: 888, h: 494, data: "mixed" } };

// Runs inside the panel, before its own scripts.
function mockPanel(scenario) {
  const now = Math.floor(Date.now() / 1000);
  window.panelIssues = [];
  addEventListener("error", (event) => window.panelIssues.push(event.message));
  addEventListener("unhandledrejection", (event) => window.panelIssues.push(String(event.reason)));
  if (scenario.brokenScene) window.fetch = async () => { throw Error("arquivo da cena ausente"); };
  if (scenario.scale) document.documentElement.style.zoom = String(scenario.scale);
  if (scenario.empty) {
    try { localStorage.removeItem("quotadesk.welcome.dismissed"); } catch {}
  } else {
    try { localStorage.setItem("quotadesk.welcome.dismissed", "1"); } catch {}
  }
  const five = (used, reset = 7200) => ({ label: "5 horas", used_percent: used, resets_at: now + reset });
  const week = (used) => ({ label: "Semanal", used_percent: used, resets_at: now + 200000 });
  const gemini = (label, used) => ({ group: "Gemini 3 Pro", label: `Gemini 3 Pro · ${label}`, used_percent: used, resets_at: now + 7000 });
  const data = {
    mixed: {
      codex: { checked_at: now - 30, windows: [five(35), week(100)] },
      claude: { checked_at: now - 780, stale: true, windows: [five(40, -120), week(62)] },
      antigravity: { windows: [], error: "O CLI não respondeu a tempo" },
    },
    old: {
      codex: { checked_at: now - 7200, stale: true, error: "Falha", notice: "Aviso de consulta simulada", resets: { available: 2, expirations: [now + 90000] }, windows: [five(20), week(100)] },
      claude: { checked_at: now - 20, stale: true, windows: [five(99.7), week(62), { label: "Custo API", group: "Anthropic API", amount: "US$ 12,34 gastos", used_percent: 0, resets_at: null }] },
      antigravity: { checked_at: now - 7200, stale: true, windows: [gemini("5 horas", 88), gemini("Semanal", 20), { group: "Claude", label: "Claude · 5 horas", used_percent: 10, resets_at: now + 7000 }] },
    },
    notice: {
      codex: { checked_at: now - 10, notice: "Aviso de consulta simulada", resets: { available: 2, expirations: [now + 90000] }, windows: [five(35), week(60)] },
      claude: { checked_at: now - 10, windows: [five(30), week(40), { label: "Custo API", group: "Anthropic API", amount: "US$ 12,34 gastos", used_percent: 100, resets_at: null }] },
      antigravity: { checked_at: now - 10, windows: [gemini("5 horas", 88), gemini("Semanal", 20)] },
    },
    renewed: {
      codex: { checked_at: now - 10, windows: [five(97, -120), week(30)] },
      claude: { checked_at: now - 10, windows: [five(30), week(40)] },
      antigravity: { windows: [] },
    },
  }[scenario.data];
  const savedConnections = scenario.empty ? [] : [
    { id: "codex", providerId: "codex", optionId: "subscription", displayName: "Codex", billingMode: "subscription", enabled: true },
    { id: "claude-sub", providerId: "claude", optionId: "subscription", displayName: "Claude Code", billingMode: "subscription", enabled: true },
    { id: "claude-api", providerId: "claude", optionId: "api", displayName: "Anthropic API", billingMode: "token_metered", enabled: true, hasSecret: true },
    { id: "openrouter", providerId: "openrouter", optionId: "credits", displayName: "OpenRouter", billingMode: "credits", enabled: false },
  ];
  const replies = {
    panel_alive: null,
    ui_demo_mode: false,
    window_preferences: { visible_providers: ["codex", "claude", "antigravity"], ...scenario.prefs },
    provider_statuses: { providers: [{ id: "codex", state: "working", detail: "", source: "" }] },
    claude_pending_sessions: [],
    codex_quota: data.codex,
    claude_quota: data.claude,
    antigravity_quota: { activity_state: "idle", quota: data.antigravity },
    provider_connections: savedConnections,
    connection_catalog: [
      { id: "claude", label: "Claude / Anthropic", options: [
        { id: "subscription", label: "Assinatura Claude", billingMode: "subscription", requiresCredential: false },
        { id: "api", label: "Anthropic API", billingMode: "token_metered", requiresCredential: true },
      ] },
      { id: "codex", label: "Codex", options: [{ id: "subscription", label: "Assinatura ChatGPT", billingMode: "subscription", requiresCredential: false }] },
      { id: "antigravity", label: "Antigravity", options: [{ id: "subscription", label: "Assinatura Google", billingMode: "subscription", requiresCredential: false }] },
      { id: "openrouter", label: "OpenRouter", options: [{ id: "credits", label: "Saldo de créditos", billingMode: "credits", requiresCredential: false }] },
    ],
    local_tools: [{ id: "claude", found: true }, { id: "codex", found: true }, { id: "antigravity", found: false }],
    verify_provider_connection: { connected: true, message: "5 horas: 35% usado" },
    save_provider_connection: null,
    set_provider_connection_enabled: false,
    claude_t3_source_enabled: false,
    agent_access: {
      enabled: true,
      cliPath: "C:\\Program Files\\QuotaDesk\\quotadesk-cli.exe",
      codex: "different",
      projection: {
        collector: "inactive",
        routes: [
          { id: "codex:trabalho", limits: [{ window: "5h", state: "unavailable", remaining: null, unit: "percent" }] },
          { id: "claude:local", limits: [{ window: "5h", state: "fresh", remaining: 68.4, unit: "percent", expires_at: new Date((now + 600) * 1000).toISOString() }, { window: "7d", state: "unavailable", remaining: null, unit: "percent" }] },
          { id: "antigravity:local/gemini", limits: [{ window: "5h", state: "stale", remaining: 40, unit: "percent", observed_at: new Date((now - 90000) * 1000).toISOString() }] },
          { id: "antigravity:local/claude-gpt", limits: [{ window: "5h", state: "ambiguous", remaining: null, unit: "percent" }] },
          { id: "openrouter:local", limits: [{ window: "balance", state: "fresh", remaining: 12.34, unit: "usd", expires_at: new Date((now + 600) * 1000).toISOString() }] },
        ],
      },
    },
    app_build_info: { version: "0.5.1", target: "Windows x64", channel: "beta", commit: "9a864c2", build_epoch: 1797780000, startup_setting_available: true },
    startup_is_enabled: false,
    turing_screen_status: { connected: false, port_name: null, supported: true },
    edge_dock_monitors: [{ id: "m1", label: "Monitor principal" }],
    usage_history: [],
    list_monitors: [],
  };
  window.__TAURI__ = {
    core: { invoke: async (name, args) => {
      if (name === "set_tray_gauges") window.trayTooltip = args.tooltip;
      if (name === "save_provider_connection") {
        savedConnections.push(args.connection);
        return null;
      }
      return replies[name] ?? null;
    } },
    event: { listen: async () => () => {} },
    window: { getCurrentWindow: () => ({ listen: async () => () => {}, onMoved: async () => () => {} }) },
  };
}

// Runs in the page that holds the panels.
async function measurePanels(scenarios) {
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const results = {};
  const measure = async ([name, scenario]) => {
    const frame = document.createElement("iframe");
    frame.style.cssText = `border:0;width:${scenario.w}px;height:${scenario.h}px`;
    frame.src = `/index.html?scenario=${name}`;
    document.body.append(frame);
    try {
      const view = () => frame.contentWindow;
      const find = (selector) => view().document.querySelector(selector);
      const until = async (ready) => {
        for (let i = 0; i < 200; i++) {
          try { if (ready()) return true; } catch { /* still loading */ }
          await wait(50);
        }
        return false;
      };
      const ready = await until(() => view().trayTooltip && find(".provider-limits > *"));
      await wait(200);
      if (scenario.dialog === "accounts-locked") {
        find("#settings-open").click();
        await until(() => find('[data-connection-id="codex"] .account-more-btn'));
        find('[data-connection-id="codex"] .account-more-btn').click();
        await until(() => find("#account-menu button"));
        [...view().document.querySelectorAll("#account-menu button")].find((b) => b.textContent.includes("Desativar")).click();
        await until(() => find("#accounts-status").textContent.includes("desativada"));
      } else if (scenario.dialog?.startsWith("welcome")) {
        await until(() => find("#welcome-dialog")?.open && find('[data-tool-checkbox]'));
        if (scenario.dialog === "welcome2" || scenario.dialog === "welcome3") {
          find("#welcome-next").click();
          await until(() => !find("#welcome-step-2").hidden && find('[data-verify-tool]'));
        }
        if (scenario.dialog === "welcome3") {
          find("#welcome-next").click();
          await until(() => !find("#welcome-step-3").hidden);
        }
        await wait(120);
      } else if (scenario.dialog?.startsWith("tab:")) {
        const tab = scenario.dialog.slice(4);
        find("#settings-open").click();
        await until(() => find("#settings-dialog")?.open);
        find(`#settings-tab-${tab}`).click();
        await wait(120);
      } else if (scenario.dialog === "editor") {
        find("#settings-open").click();
        await until(() => find("#add-connection-quick"));
        find("#add-connection-quick").click();
        await until(() => find("#connections-dialog")?.open);
        await wait(120);
      }
      const doc = view().document;
      const box = (element) => { const { left, right, top, bottom } = element.getBoundingClientRect(); return { left, right, top, bottom }; };
      const openDialog = doc.querySelector("dialog[open]");
      const scope = openDialog ?? doc;
      const shown = [...scope.querySelectorAll("*")].filter((element) => element.getClientRects().length);
      const style = (element) => view().getComputedStyle(element);
      const minFont = openDialog ? 11.9 : 11;
      const dialogBox = openDialog ? box(openDialog) : null;
      const footer = openDialog?.querySelector(".welcome-footer, .connections-footer");
      const footerBox = footer ? box(footer) : null;
      const footerButtons = footer ? [...footer.querySelectorAll("button")].filter((b) => b.getClientRects().length).map(box) : [];
      const clippedInDialog = openDialog ? shown.filter((el) => {
        if (el.closest(".sr-only")) return false;
        const own = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
        if (!own) return false;
        const cs = style(el);
        if (cs.textOverflow === "ellipsis") return false;
        return (el.scrollWidth > el.clientWidth + 2 && cs.overflowX !== "visible" && el.clientWidth > 0);
      }).map((el) => `${el.className || el.tagName}:${el.textContent.trim().slice(0, 40)} ${el.clientWidth}/${el.scrollWidth}`) : [];

      results[name] = {
        ready,
        cardsOnly: doc.body.classList.contains("is-cards-only"),
        startupBottom: doc.querySelector("#welcome-startup-toggle")?.getBoundingClientRect().bottom,
        isDialog: Boolean(openDialog),
        focusOnClose: Boolean(openDialog && doc.activeElement?.classList?.contains("dialog-close")),
        issues: view().panelIssues,
        tray: view().trayTooltip,
        tinyText: shown.filter((element) => !element.closest(".sr-only") && !element.classList.contains("switch")
          && [...element.childNodes].some((node) => node.nodeType === 3 && node.textContent.trim())
          && parseFloat(style(element).fontSize) < minFont).map((element) => `${element.textContent.trim().slice(0, 30)}(${style(element).fontSize})`),
        smallTargets: shown.filter((element) => element.matches("button, select, [role=button], input[type=checkbox], input:not(label input)"))
          .filter((element) => { const { width, height } = element.getBoundingClientRect(); return width < 23.9 || height < 23.9; })
          .map((element) => `${element.id || element.className || element.type}`),
        clippedInDialog,
        dialogOverflowX: openDialog ? (openDialog.scrollWidth > openDialog.clientWidth + 2) : false,
        list: box(doc.querySelector("#providers")),
        primary: [...doc.querySelectorAll(".primary-button")].map((button) => style(button).backgroundColor),
        highlight: (() => { const probe = doc.createElement("i"); probe.style.color = "Highlight"; doc.body.append(probe); const { color } = style(probe); probe.remove(); return color; })(),
        cards: [...doc.querySelectorAll(".provider:not([hidden])")].map((card) => ({
          id: card.dataset.provider,
          ...box(card),
          text: card.querySelector(".provider-limits").innerText.replace(/\s+/g, " "),
          contentBottom: Math.max(...[...card.querySelectorAll(".provider-limits > *, .provider-group-picker:not([hidden])")].map((row) => row.getBoundingClientRect().bottom)),
          meters: [...card.querySelectorAll("[role=meter]")].map((meter) => meter.getAttribute("aria-label")),
        })),
        pillsCut: [...doc.querySelectorAll(".provider-pill")].filter((pill) => pill.scrollWidth > pill.clientWidth + 1).map((pill) => `${pill.textContent.trim()} ${pill.clientWidth}/${pill.scrollWidth} ${style(pill).fontSize}`),
        tracks: [...doc.querySelectorAll(".quota-track")].map((track) => style(track).backgroundImage),
        dialog: openDialog && {
          ...dialogBox,
          footerBox,
          footerButtons,
          accountsStatus: doc.querySelector("#accounts-status")?.textContent ?? "",
          accountsStatusBox: doc.querySelector("#accounts-status")?.getClientRects().length ? box(doc.querySelector("#accounts-status")) : null,
          agentDetailsVisible: Boolean(doc.querySelector("#agent-access-details") && !doc.querySelector("#agent-access-details").hidden),
          agentBlockedVisible: Boolean(doc.querySelector("#agent-access-blocked") && !doc.querySelector("#agent-access-blocked").hidden),
          agentText: doc.querySelector("#agent-access-details")?.innerText ?? "",
        },
      };
    } finally {
      frame.remove();
    }
  };
  for (const entry of Object.entries(scenarios)) {
    await measure(entry).catch((error) => { results[entry[0]] = { failure: String(error) }; });
  }
  await fetch("/results", { method: "POST", body: JSON.stringify(results) });
}

const TYPES = { ".js": "text/javascript", ".css": "text/css", ".html": "text/html", ".svg": "image/svg+xml", ".png": "image/png", ".ttf": "font/ttf", ".woff2": "font/woff2" };
async function run(scenarios, name, flags = []) {
  const profile = await mkdtemp(path.join(os.tmpdir(), "qd-edge-layout-"));
  let deliver;
  const results = new Promise((resolve) => { deliver = resolve; });
  const server = createServer(async (request, response) => {
    const url = new URL(request.url, "http://localhost");
    if (url.pathname === "/results") {
      let body = "";
      for await (const part of request) body += part;
      deliver(JSON.parse(body));
      return response.end();
    }
    if (url.pathname === "/") {
      response.setHeader("Content-Type", "text/html");
      return response.end(`<!doctype html><body style="margin:0"><script>(${measurePanels})(${JSON.stringify(scenarios)})</script>`);
    }
    const file = path.resolve(root, `.${decodeURIComponent(url.pathname)}`);
    try {
      if (!file.startsWith(path.resolve(root) + path.sep)) throw Error("fora da pasta");
      let content = await readFile(file);
      if (url.searchParams.has("scenario")) {
        const scenario = scenarios[url.searchParams.get("scenario")];
        content = String(content).replace("<head>", () => `<head><script>(${mockPanel})(${JSON.stringify(scenario)})</script>`);
      }
      response.setHeader("Content-Type", TYPES[path.extname(file)] ?? "application/octet-stream");
      response.end(content);
    } catch { response.statusCode = 404; response.end(); }
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const edge = process.env.QDESK_EDGE_PATH || path.join(process.env["ProgramFiles(x86)"] || "C:/Program Files (x86)", "Microsoft/Edge/Application/msedge.exe");
  const height = 700;
  const child = spawn(edge, ["--headless=new", "--disable-gpu", "--disable-extensions", "--disable-background-networking", "--no-first-run",
    "--no-default-browser-check", "--hide-scrollbars", `--window-size=900,${height}`, `--user-data-dir=${profile}`, ...flags, "--remote-debugging-port=0",
    `http://127.0.0.1:${server.address().port}/`], { stdio: "ignore" });
  const closed = new Promise((resolve) => child.on("close", resolve));
  let timer;
  try {
    return await Promise.race([results, new Promise((_, reject) => {
      timer = setTimeout(() => reject(Error(`${name}: o Edge não terminou em 90 segundos`)), 90_000);
      child.on("error", reject);
    })]);
  } finally {
    clearTimeout(timer);
    child.kill();
    await closed;
    server.close();
    server.closeAllConnections();
    await rm(profile, { recursive: true, force: true, maxRetries: 3 }).catch(() => {});
  }
}

const problems = [];
// Run one Edge instance at a time to stay within low-RAM limits.
const normal = await run(SCENARIOS, "normal");
const dialogs = await run(DIALOG_SCENARIOS, "dialogs");
const contrast = await run(CONTRAST, "contrast", ["--force-high-contrast"]);
const all = { ...normal, ...dialogs, ...contrast };
if (process.env.QDESK_LAYOUT_DEBUG) console.log(JSON.stringify(all, null, 1));
const check = (value, message) => { if (!value) problems.push(message); };
check(all.noScene.cardsOnly, "noScene: sem a arte do escritório, o painel devia mostrar só os cartões");
check(!all.mixed.cardsOnly, "mixed: a cena sumiu");
check(all.welcome3_888.startupBottom <= all.welcome3_888.dialog?.footerBox.top, "welcome3_888: Iniciar com o Windows ficou abaixo da dobra");
for (const [name, result] of Object.entries(all)) {
  if (result.failure) { problems.push(`${name}: ${result.failure}`); continue; }
  check(result.ready, `${name}: o painel não carregou`);
  check(!result.issues.length, `${name}: ${result.issues.join("; ")}`);
  check(!result.tinyText.length, `${name}: texto abaixo do mínimo: ${result.tinyText.join(" | ")}`);
  check(!result.smallTargets.length, `${name}: alvo abaixo de 24 px: ${result.smallTargets.join(" | ")}`);
  check(!result.focusOnClose, `${name}: foco inicial caiu no botão X`);
  check(!result.clippedInDialog?.length, `${name}: texto cortado no diálogo: ${result.clippedInDialog?.join(" | ")}`);
  check(!result.dialogOverflowX, `${name}: diálogo estourou na horizontal`);
  if (result.isDialog && result.dialog?.footerBox) {
    const d = result.dialog;
    check(d.footerBox.bottom <= d.bottom + 2, `${name}: rodapé do diálogo cortado`);
    for (const btn of d.footerButtons) {
      check(btn.left >= d.left - 1 && btn.right <= d.right + 1 && btn.bottom <= d.bottom + 2, `${name}: botão do rodapé fora do diálogo`);
    }
  }
  if (!result.isDialog) {
    check(!result.pillsCut.length, `${name}: estado cortado: ${result.pillsCut.join(" | ")}`);
    const cards = result.cards;
    for (const [index, card] of cards.entries()) {
      check(card.contentBottom <= card.bottom + 1, `${name}/${card.id}: conteúdo passa do cartão`);
      for (const next of cards.slice(index + 1)) {
        const apart = card.right <= next.left + 1 || next.right <= card.left + 1 || card.bottom <= next.top + 1 || next.bottom <= card.top + 1;
        check(apart, `${name}: ${card.id} e ${next.id} se sobrepõem`);
      }
      if (name !== "narrow" && name !== "connections") check(card.bottom <= result.list.bottom + 1, `${name}/${card.id}: cartão cortado em ${Math.round(card.bottom - result.list.bottom)} px`);
    }
  }
}
const text = (name, id) => all[name].cards?.find((card) => card.id === id)?.text ?? "";
const says = (name, id, pattern) => check(pattern.test(text(name, id)), `${name}/${id}: falta ${pattern} em "${text(name, id)}"`);
const never = (name, id, pattern) => check(!pattern.test(text(name, id)), `${name}/${id}: não devia dizer ${pattern}: "${text(name, id)}"`);
says("mixed", "codex", /esgotada 100%.*Esgotada · 0% restante/);
says("mixed", "claude", /Desatualizada há 13 min.*Renovada/i);
says("mixed", "antigravity", /não respondeu a tempo.*F5/);
says("old", "codex", /Aviso de consulta simulada.*Desatualizada há 2 h.*esgotada \(antigo\).*0% na última leitura/);
says("old", "claude", /Desatualizada há menos de 1 min.*99%.*1% restante/);
never("old", "claude", /agora|esgotada/i);
says("old", "antigravity", /Desatualizada há 2 h/);
check(all.old.cards.every((card) => card.meters.every((label) => label.includes("leitura antiga"))), "old: medidor sem dizer que a leitura é antiga");
check(!/agora/.test(all.old.tray) && /há menos de 1 min/.test(all.old.tray), `old: dica da bandeja: ${all.old.tray}`);
says("retroOld", "antigravity", /DESATUALIZADO há 2 h/);
says("retroOld", "codex", /DESATUALIZADO há 2 h.*Aviso de consulta simulada/);
says("retroRenewed", "codex", /USO SEMANAL.*30%.*5H renovada/);
never("retroRenewed", "codex", /97%/);
check(contrast.contrast.tracks?.length && contrast.contrast.tracks.every((image) => image === "none"), "contrast: a trilha mantém o padrão escuro");
check(contrast.contrast.primary?.length && contrast.contrast.primary.every((color) => color === contrast.contrast.highlight), `contrast: ação principal sem destaque: ${contrast.contrast.primary}`);
says("notice", "codex", /Aviso de consulta simulada.*65% restante/);
says("retroNotice", "codex", /Aviso de consulta simulada/);
never("notice", "claude", /esgotada|Arquivo/i);
const dialog = all.connections.dialog;
if (dialog) {
  check(/desativada/.test(dialog.accountsStatus), `connections: confirmação ausente: ${dialog.accountsStatus}`);
  check(dialog.accountsStatusBox && dialog.accountsStatusBox.right <= dialog.right + 1 && dialog.accountsStatusBox.bottom <= dialog.bottom + 1, "connections: aviso cortado");
}
for (const name of ["settings_contas_888", "settings_contas_600", "settings_contas_340", "settings_contas_scale12"]) {
  const d = all[name]?.dialog;
  check(d?.agentDetailsVisible && d?.agentBlockedVisible, `${name}: seção Cotas para agentes não abriu com o aviso de arquivo bloqueado`);
  check(d?.agentText?.includes("A conta em uso não é a vinculada"), `${name}: texto longo do Codex ausente em Cotas para agentes`);
}
if (problems.length) {
  console.log(`FAIL\n- ${problems.join("\n- ")}`);
  process.exitCode = 1;
} else console.log("PASS");

import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, realpath, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const testsDir = path.dirname(fileURLToPath(import.meta.url));
const desktopDir = path.resolve(testsDir, "..");
const repoDir = path.resolve(desktopDir, "../..");
const labHtmlPath = path.join(desktopDir, "lab", "index.html");
const labDir = path.dirname(labHtmlPath);
const labFileUrl = pathToFileURL(labHtmlPath).href;

// 1. Static & offline integrity checks (U1 & U2)
const html = await readFile(labHtmlPath, "utf8");
assert.doesNotMatch(html, /https?:\/\//i, "Lab HTML não pode conter URLs http/https externas");
assert.doesNotMatch(html, /__TAURI__/, "Lab HTML não pode depender de Tauri/IPC");
assert.doesNotMatch(html, /\bfetch\s*\(/, "Lab HTML não pode usar fetch()");
assert.doesNotMatch(html, /ui\/assets\//, "Lab HTML não pode depender de ativos ignorados em ui/assets/");

const tracked = new Set(
  execFileSync("git", ["ls-files"], { cwd: repoDir, encoding: "utf8" })
    .split(/\r?\n/)
    .filter(Boolean)
);

const staticAssetRefs = [
  ...[...html.matchAll(/url\("([^"]+)"\)/g)].map((m) => m[1]),
  ...[...html.matchAll(/src="([^"]+)"/g)].map((m) => m[1]).filter((ref) => !ref.includes("${")),
];
assert.ok(staticAssetRefs.length >= 16, "Ativos locais esperados não encontrados no HTML");
for (const ref of staticAssetRefs) {
  const abs = path.resolve(labDir, ref);
  assert.ok(existsSync(abs), `Ativo ausente em disco: ${ref}`);
  const relRepo = path.relative(repoDir, abs).replaceAll("\\", "/");
  assert.ok(tracked.has(relRepo), `Ativo não rastreado no Git: ${relRepo}`);
}

for (const icon of ["ellipsis", "chevron-left", "chevron-right", "maximize", "chevron-up", "volume-2", "volume-x"]) {
  const iconRel = `apps/desktop/ui/icons/lucide/${icon}.svg`;
  assert.ok(tracked.has(iconRel), `Ícone não rastreado: ${iconRel}`);
}

const dynamicProviders = ["codex", "claude", "antigravity", "magnific", "figma", "openrouter"];
for (const id of dynamicProviders) {
  const logoRel = `src/QuotaDesk/assets/${id}-logo.png`;
  assert.ok(tracked.has(logoRel), `Logo não rastreado: ${logoRel}`);
}
for (const plateRel of ["src/QuotaDesk/assets/office/voxel-loft.png", "src/QuotaDesk/assets/voxel-office.png"]) {
  assert.ok(tracked.has(plateRel), `Plate não rastreado: ${plateRel}`);
}

const settingsBlock = html.match(/<dialog id="settings-dialog"[\s\S]*?<\/dialog>/)?.[0] ?? "";
const tabs = [...settingsBlock.matchAll(/<button[^>]*role="tab"[^>]*data-settings-tab="([^"]+)"[^>]*>/g)].map((m) => m[1]);
assert.deepEqual(tabs, ["geral", "conexoes", "cartoes", "tela-usb", "aparencia", "avisos", "sobre"], "As 7 abas de Configurações devem corresponder à UI atual");

// 2. Live headless Edge verification directly over file:// via CDP (U1, U2, U3, U4)
const edgePath = process.env.QDESK_EDGE_PATH
  || path.join(process.env["ProgramFiles(x86)"] || "C:/Program Files (x86)", "Microsoft/Edge/Application/msedge.exe");
assert.ok(existsSync(edgePath), `Microsoft Edge não encontrado em ${edgePath}`);

const tempRoot = await realpath(os.tmpdir());
const profile = await mkdtemp(path.join(tempRoot, "qd-lab-smoke-"));

let edge = null;
let ws = null;
try {
  const wsUrl = await new Promise((resolve, reject) => {
    edge = spawn(edgePath, [
      "--headless=new",
      "--disable-gpu",
      "--disable-background-networking",
      "--disable-extensions",
      "--no-first-run",
      "--no-default-browser-check",
      "--remote-debugging-port=0",
      "--window-size=1080,820",
      `--user-data-dir=${profile}`,
      "about:blank",
    ], { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });

    let stderr = "";
    const timer = setTimeout(() => reject(new Error(`Edge não iniciou CDP em 20s: ${stderr}`)), 20_000);
    edge.stderr.setEncoding("utf8");
    edge.stderr.on("data", (chunk) => {
      stderr += chunk;
      const match = stderr.match(/DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser\/[^\s]+)/);
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
    edge.on("error", (err) => { clearTimeout(timer); reject(err); });
    edge.on("exit", (code) => { clearTimeout(timer); reject(new Error(`Edge encerrou cedo (${code}): ${stderr}`)); });
  });

  // Discover page target on 127.0.0.1
  const debugPort = new URL(wsUrl).port;
  const targets = await fetch(`http://127.0.0.1:${debugPort}/json/list`).then((r) => r.json());
  const pageTarget = targets.find((t) => t.type === "page");
  assert.ok(pageTarget?.webSocketDebuggerUrl, "Alvo de página CDP não encontrado");

  ws = new WebSocket(pageTarget.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", reject, { once: true });
  });

  let nextId = 1;
  const pending = new Map();
  const externalRequests = [];
  const runtimeErrors = [];
  let loadResolve = null;

  ws.addEventListener("message", (event) => {
    const msg = JSON.parse(String(event.data));
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message));
      else resolve(msg.result);
      return;
    }
    if (msg.method === "Network.requestWillBeSent") {
      const url = msg.params?.request?.url || "";
      if (/^https?:\/\//i.test(url)) externalRequests.push(url);
    } else if (msg.method === "Runtime.exceptionThrown") {
      runtimeErrors.push(msg.params?.exceptionDetails?.text || "Runtime exception");
    } else if (msg.method === "Runtime.consoleAPICalled" && msg.params?.type === "error") {
      runtimeErrors.push(msg.params.args.map((a) => a.value ?? a.description).join(" "));
    } else if (msg.method === "Page.loadEventFired" && loadResolve) {
      loadResolve();
      loadResolve = null;
    }
  });

  const cdp = (method, params = {}) => new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
  });

  const evaluate = async (expression) => {
    const res = await cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (res.exceptionDetails) {
      throw new Error(res.exceptionDetails.exception?.description || res.exceptionDetails.text || "Evaluation failed");
    }
    return res.result?.value;
  };

  await cdp("Page.enable");
  await cdp("Runtime.enable");
  await cdp("Network.enable");

  const loaded = new Promise((resolve) => { loadResolve = resolve; });
  await cdp("Page.navigate", { url: labFileUrl });
  await loaded;

  // Give local image preloading a brief moment
  await evaluate(`new Promise(r => setTimeout(r, 250))`);

  // Run comprehensive DOM & interaction checks directly on file://
  const report = await evaluate(`(() => {
    const $ = (s) => document.querySelector(s);
    const $$ = (s) => [...document.querySelectorAll(s)];
    const assert = (cond, msg) => { if (!cond) throw new Error(msg); };
    const key = (el, k) => el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
    const setSelect = (el, val) => { el.value = val; el.dispatchEvent(new Event("change", { bubbles: true })); };

    // A. Initial healthy scenario & loaded images
    const imgs = $$("img");
    assert(imgs.length > 0, "Nenhuma imagem renderizada");
    const brokenImgs = imgs.filter((img) => !img.complete || img.naturalWidth === 0).map((img) => img.getAttribute("src"));
    assert(brokenImgs.length === 0, "Imagens quebradas: " + brokenImgs.join(", "));
    assert($('[data-provider="codex"]')?.dataset.freshness === "live", "Codex deveria iniciar live");
    assert($('[data-provider="magnific"]')?.dataset.paused === "true", "Magnific deveria iniciar pausada");
    assert($("#pending-count").textContent === "2" && !$("#pending-count").hidden, "Pendências iniciais esperadas = 2");

    // B. Settings dialog & all 7 tabs + keyboard navigation
    $("#settings-open").click();
    assert($("#settings-dialog").open, "Configurações não abriram");
    const tabOrder = ["geral", "conexoes", "cartoes", "tela-usb", "aparencia", "avisos", "sobre"];
    assert(!$("#settings-page-geral").hidden, "Aba Geral deve iniciar visível");
    for (let i = 0; i < tabOrder.length - 1; i++) {
      const current = $("#settings-tab-" + tabOrder[i]);
      key(current, "ArrowRight");
      const nextName = tabOrder[i + 1];
      assert(document.activeElement === $("#settings-tab-" + nextName), "ArrowRight não focou " + nextName);
      assert(!$("#settings-page-" + nextName).hidden, "Painel " + nextName + " não ficou visível");
      assert($("#settings-page-" + tabOrder[i]).hidden, "Painel anterior " + tabOrder[i] + " continuou visível");
    }
    key($("#settings-tab-sobre"), "Home");
    assert(document.activeElement === $("#settings-tab-geral"), "Home não voltou para Geral");
    key($("#settings-tab-geral"), "End");
    assert(document.activeElement === $("#settings-tab-sobre"), "End não foi para Sobre");
    $("#check-app-update").click();
    assert($("#app-update-status").textContent.includes("offline"), "Verificação de update deve permanecer offline");

    // C. Paused legacy integration in Conexões tab + Conexões avançadas dialog
    $("#settings-tab-conexoes").click();
    assert($("#connection-reading-codex").textContent.includes("Leitura válida"), "Conexões deve mostrar Leitura válida para Codex");
    assert($("#provider-link-settings-list").textContent.includes("Integração pausada"), "Aba Conexões deve indicar Magnific pausada");
    $("#manage-connections").click();
    assert($("#connections-dialog").open, "Modal Conexões avançadas não abriu");
    const pausedRow = $('[data-connection-id="fixture-magnific"]');
    assert(pausedRow, "Conexão pausada fixture-magnific ausente");
    assert(pausedRow.querySelector(".connection-status-pill")?.textContent === "Pausada", "Badge da Magnific deve ser Pausada");
    const pausedCheck = pausedRow.querySelector('input[type="checkbox"]');
    assert(pausedCheck.disabled && !pausedCheck.checked, "Checkbox da Magnific deve estar desabilitado e desmarcado");
    const pausedButtons = [...pausedRow.querySelectorAll(".connection-actions button")];
    assert(pausedButtons.length === 1 && pausedButtons[0].textContent === "Remover", "Ações da Magnific devem ter somente Remover");
    $("#connections-settings").click();
    assert($("#settings-dialog").open && !$("#settings-page-conexoes").hidden, "Botão Voltar não retornou para Configurações → Conexões");

    // D. Turing orientation 320x480 <-> 480x320 and pagination
    $("#settings-tab-tela-usb").click();
    assert($("#turing-status").textContent.includes("Conectada em COM4"), "Estado inicial Turing esperado: COM4");
    $("#turing-sim-open").click();
    assert($("#turing-dialog").open, "Simulador Turing não abriu");
    const simCanvas = $("#turing-sim-canvas");
    assert(simCanvas.width === 320 && simCanvas.height === 480, "Turing deve iniciar em 320x480");
    assert($("#turing-sim-info").textContent.includes("320×480"), "Toolbar Turing deve mostrar 320×480");
    $("#turing-sim-orientation").click();
    assert(simCanvas.width === 480 && simCanvas.height === 320, "Turing não alternou para 480x320");
    assert($("#turing-sim-info").textContent.includes("480×320"), "Toolbar Turing deve mostrar 480×320");
    assert($("#turing-landscape-toggle").getAttribute("aria-pressed") === "true", "Switch Tela USB deitada não sincronizou");
    $("#turing-sim-next").click();
    assert($("#turing-sim-info").textContent.includes("Pág 2/2"), "Paginação Turing não avançou para Pág 2/2");
    $("#turing-sim-back").click();
    assert($("#settings-dialog").open && !$("#settings-page-tela-usb").hidden, "Voltar do Turing não retornou para Tela USB");
    $("#close-settings").click();
    assert(document.activeElement === $("#settings-open"), "Fechar Configurações não devolveu foco ao botão de abertura");

    // E. Scenario switching (stale, weekly-exhausted, provider-unavailable, turing-disconnected)
    setSelect($("#lab-scenario"), "stale");
    assert($('[data-provider="codex"]').dataset.freshness === "stale", "Cenário stale não marcou Codex como stale");
    assert($('[data-provider="codex"]').textContent.includes("Leitura desatualizada"), "Aviso de leitura desatualizada ausente");
    const prevLastValid = $("#last-valid-refresh").textContent;
    const prevLastRefresh = $("#last-refresh").textContent;
    $("#refresh-providers").click();
    assert($("#last-refresh").textContent !== prevLastRefresh, "Refresh simulado deveria avançar último ciclo");
    assert($("#last-valid-refresh").textContent === prevLastValid, "Refresh em stale não pode sobrescrever última leitura válida");

    setSelect($("#lab-scenario"), "weekly-exhausted");
    assert($('[data-provider="claude"]').textContent.includes("100%"), "Cenário semanal esgotada deveria mostrar 100% no Claude");

    setSelect($("#lab-scenario"), "provider-unavailable");
    assert($('[data-provider="codex"]').dataset.freshness === "offline", "Cenário indisponível deveria marcar Codex offline");
    assert($('[data-provider="codex"]').textContent.includes("indisponível"), "Cenário indisponível deveria exibir motivo honesto");
    assert($('[data-provider="claude"]').dataset.freshness === "live", "Claude deve continuar live como contraste");

    setSelect($("#lab-scenario"), "turing-disconnected");
    $("#settings-open").click();
    $("#settings-tab-tela-usb").click();
    assert($("#turing-status").textContent.includes("Nenhuma tela USB encontrada"), "Cenário Turing desconectada não refletido em Tela USB");
    $("#turing-sim-open").click();
    assert($("#turing-sim-usb-banner").classList.contains("is-disconnected"), "Banner de Turing desconectada não aplicado");
    $("#close-turing-sim").click();

    // F. Card menu keyboard accessibility & history pagination
    setSelect($("#lab-scenario"), "healthy");
    const opener = $('[data-provider="codex"] .provider-menu');
    assert(opener, "Botão de menu do Codex ausente");
    opener.click();
    const firstItem = $("#card-menu button");
    assert(document.activeElement === firstItem, "Menu do cartão não recebeu foco inicial");
    key(firstItem, "ArrowDown");
    assert(document.activeElement.textContent.includes("Histórico"), "ArrowDown não avançou para Histórico");
    key(document.activeElement, "Escape");
    assert($("#card-menu").hidden && document.activeElement === opener, "Escape não fechou menu devolvendo foco");
    key(opener, "ArrowUp");
    assert(document.activeElement.textContent.includes("Ocultar"), "ArrowUp no gatilho não abriu no último item");
    key(document.activeElement, "Tab");
    assert($("#card-menu").hidden && document.activeElement === opener, "Tab não devolveu foco ao sair do menu");

    opener.click();
    [...$$("#card-menu button")].find((b) => b.textContent.includes("Histórico")).click();
    assert($("#history-dialog").open, "Modal de histórico não abriu");
    assert($("#history-sample-rows").children.length === 100, "Página 1 do histórico deve ter 100 linhas");
    $("#history-samples").open = true;
    $("#history-samples-next").click();
    assert($("#history-sample-rows").children.length === 3, "Página 2 do histórico deve ter 3 linhas");
    $("#close-history").click();
    assert(document.activeElement === opener, "Fechar Histórico não devolveu foco ao menu do cartão");

    // G. Open the settings from the lab and simulate actual controls.
    $("#lab-open-settings").click();
    $("#settings-tab-geral").click();
    $("#startup-toggle").click();
    assert($("#startup-toggle").getAttribute("aria-pressed") === "true", "Inicialização simulada não ligou");
    setSelect($("#refresh-interval"), "60");
    const lastCycle = $("#last-refresh").textContent;
    $("#refresh-now").click();
    const clockSeconds = (stamp) => stamp.match(/[0-9]{2}:[0-9]{2}:[0-9]{2}/)[0].split(":").reduce((total, part) => total * 60 + Number(part), 0);
    assert((clockSeconds($("#last-refresh").textContent) - clockSeconds(lastCycle) + 86400) % 86400 === 60, "Ciclo não respeitou os 60 segundos escolhidos");
    $("#dock-enabled-toggle").click();
    setSelect($("#dock-monitor"), "secondary");
    setSelect($("#dock-edge"), "left");
    setSelect($("#dock-style"), "classic");
    $("#dock-pinned-toggle").click();
    $("#close-settings").click();
    assert(document.activeElement === $("#lab-open-settings"), "Configurações não devolveu foco ao atalho do laboratório");
    assert(!$("#lab-dock").hidden && $("#lab-dock").dataset.edge === "left" && $("#lab-dock").dataset.style === "classic", "A barra não refletiu estilo e borda selecionados");
    assert($("#lab-dock-monitor-label").textContent.includes("Monitor 2") && $("#lab-dock-pin").getAttribute("aria-pressed") === "true", "Monitor e fixação não foram aplicados");
    assert($("#lab-dock-items meter") && $("#lab-dock-items").textContent.includes("MagnificPausada"), "A barra não exibiu cotas e a integração pausada");

    // H. Drag a provider, then change the dashboard through first-run setup.
    $("#lab-open-settings").click();
    $("#settings-tab-cartoes").click();
    const firstCard = $("#provider-settings-list .provider-setting-row");
    const lastCard = $("#provider-settings-list .provider-setting-row:last-child");
    const draggedId = firstCard.dataset.providerId;
    const drag = new DataTransfer();
    firstCard.querySelector(".provider-drag-handle").dispatchEvent(new DragEvent("dragstart", { dataTransfer: drag, bubbles: true }));
    lastCard.dispatchEvent(new DragEvent("drop", { dataTransfer: drag, bubbles: true, cancelable: true }));
    const movedCard = $("#provider-settings-list .provider-setting-row:last-child");
    assert(movedCard.dataset.providerId === draggedId, "Arraste não deslocou o cartão para o fim");
    const movedHandle = movedCard.querySelector(".provider-drag-handle");
    movedHandle.focus();
    key(movedHandle, "ArrowUp");
    assert(document.activeElement.closest(".provider-setting-row")?.dataset.providerId === draggedId, "A ordenação por teclado perdeu o foco do cartão movido");
    assert($("#provider-settings-list .provider-setting-row:nth-last-child(2)").dataset.providerId === draggedId, "ArrowUp não subiu o cartão");
    $("#close-settings").click();
    $("#lab-open-welcome").click();
    assert($("#welcome-dialog").open, "Primeiro acesso não abriu");
    $$("#welcome-dialog input:checked").forEach((control) => control.click());
    assert($("#welcome-continue").disabled, "Primeiro acesso permitiu painel vazio");
    $('#welcome-dialog input[value="codex"]').click();
    $("#welcome-verify-all").click();
    assert($("#welcome-status").textContent.includes("1 de 1"), "Verificação simulada do primeiro acesso não refletiu a seleção");
    $("#welcome-manage-connections").click();
    assert($("#connections-dialog").open, "Primeiro acesso não abriu Gerenciar conexões");
    $("#connections-settings").click();
    assert($("#welcome-dialog").open && document.activeElement === $("#welcome-manage-connections"), "Voltar das conexões não restaurou o primeiro acesso");
    $("#welcome-continue").click();
    assert(!$("#welcome-dialog").open && $$("#providers .provider").length === 1, "O painel não aplicou a seleção de primeiro acesso");
    assert($$("#lab-dock-items li").length === 1, "A barra não acompanhou os provedores selecionados");

    // I. Minimize, reopen and close using the simulated tray.
    $("#minimize-header").click();
    assert($("#lab-panel").hidden && !$("#lab-panel-standby").hidden, "Minimizar não recolheu o painel");
    $("#lab-open-tray").click();
    $("#lab-tray-restore").click();
    assert(!$("#lab-panel").hidden && $("#lab-panel-standby").hidden, "Bandeja não reabriu o painel");
    $("#lab-open-tray").click();
    $("#lab-tray-settings").click();
    assert($("#settings-dialog").open && !$("#settings-page-geral").hidden, "Bandeja não abriu Configurações em Geral");
    const beforeTrayRefresh = $("#last-refresh").textContent;
    $("#close-settings").click();
    assert(document.activeElement === $("#lab-open-tray"), "Configurações não devolveu foco à bandeja");
    $("#lab-open-tray").click();
    $("#lab-tray-refresh").click();
    assert($("#last-refresh").textContent !== beforeTrayRefresh, "Atualizar pela bandeja não avançou o ciclo");
    $("#lab-open-tray").click();
    $("#lab-tray-exit").click();
    assert($("#exit-dialog").open && $("#exit-startup-checkbox").checked, "Confirmação de saída não refletiu a inicialização escolhida");
    $("#exit-confirm").click();
    assert($("#lab-panel").hidden && $("#lab-dock").hidden, "Encerrar na bandeja não recolheu painel e barra");

    // J. Reset to initial condition
    $("#lab-reset").click();
    assert($("#lab-scenario").value === "healthy", "Reset não restaurou cenário healthy");
    assert($("#turing-sim-canvas").width === 320 && $("#turing-sim-canvas").height === 480, "Reset não restaurou Turing 320x480");
    assert(!$("#settings-page-geral").hidden, "Reset não restaurou aba Geral");

    return { ok: true, scenariosChecked: 5, tabsChecked: tabOrder.length, imagesChecked: imgs.length };
  })()`);

  // K. Narrow viewport accessibility check (390x780)
  await cdp("Emulation.setDeviceMetricsOverride", {
    width: 390, height: 780, deviceScaleFactor: 1, mobile: false,
  });
  await evaluate(`new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))`);
  const narrowMetrics = await evaluate(`({
    scrollWidth: document.documentElement.scrollWidth,
    clientWidth: document.documentElement.clientWidth,
    cardCount: document.querySelectorAll(".provider").length,
    firstCardWidth: document.querySelector(".provider")?.getBoundingClientRect().width || 0
  })`);
  assert.ok(narrowMetrics.scrollWidth <= narrowMetrics.clientWidth + 1, `Overflow horizontal em largura estreita: ${JSON.stringify(narrowMetrics)}`);
  assert.ok(narrowMetrics.firstCardWidth >= 280, `Cartão estreito demais em 390px: ${narrowMetrics.firstCardWidth}`);

  assert.deepEqual(externalRequests, [], `Requisições externas detectadas: ${externalRequests.join(", ")}`);
  assert.deepEqual(runtimeErrors, [], `Erros de runtime/console: ${runtimeErrors.join(" | ")}`);

  console.log(`PASS lab-ui-smoke (file:// offline, ${report.scenariosChecked} cenários, ${report.tabsChecked} abas, primeiro acesso, bandeja, barra lateral, arraste, ${report.imagesChecked} imagens rastreadas, 0 requisições externas, narrow ${narrowMetrics.scrollWidth}/${narrowMetrics.clientWidth}px)`);
} finally {
  if (ws && ws.readyState === WebSocket.OPEN) ws.close();
  if (edge) edge.kill();
  const resolvedProfile = await realpath(profile);
  if (path.dirname(resolvedProfile) === tempRoot && path.basename(resolvedProfile).startsWith("qd-lab-smoke-")) {
    try { await rm(resolvedProfile, { recursive: true, force: true, maxRetries: 3 }); }
    catch { /* Edge may release file handles slightly after exit */ }
  }
}

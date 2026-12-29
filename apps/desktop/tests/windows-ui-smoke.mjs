import { createServer } from "node:http";
import { readFile, mkdtemp, realpath, rm } from "node:fs/promises";
import path from "node:path";
import os from "node:os";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../ui/", import.meta.url)).replace(/[\\/]$/, "");
const tempRoot = await realpath(os.tmpdir());
const profile = await mkdtemp(path.join(tempRoot, "qd-edge-smoke-"));
const smoke = String.raw`
const issues = [];
window.addEventListener("error", e => issues.push(e.message));
window.addEventListener("unhandledrejection", e => issues.push(String(e.reason)));
const sample = Array.from({length:103}, (_,i)=>({ts:1797780000+i*60,windowLabel:"Semanal",usedPercent:i/2}));
let readingFails = false;
let panelHideCalls = 0;
let creditBalance = {checked_at:1797780000,windows:[{label:"Créditos",used_percent:25,amount:"US$ 75 conta A"}]};
creditBalance.accounts = {"fixture-openrouter":{...creditBalance}};
let holdSave = null, claudeIsOld = false;
let holdQuota = null, claudeQuota = {windows:[]}, prefsFail = false, lastSecret = null, enabledCalls = [];
// A slow reading: the answer is what was true when it was asked.
const slowly = async (answer) => { const kept = structuredClone(answer); if (holdQuota) await holdQuota; return kept; };
let endLogin = null, holdBalance = null, holdVerify = null;
let tray = null;
let localToolsMode = "mixed";
let updateGuideCalls = [];
let openGuideCalls = [];
let agentAccessCalls = 0, setAgentAccessCalls = 0, linkCodexCalls = 0;
let agentSetError = null, agentLinkError = null, agentReadError = null;
let holdAgentRead = null, holdAgentSet = null, holdAgentLink = null;
let agentState = {
  enabled: false,
  cliPath: "C:\\Program Files\\QuotaDesk\\Usuários\\quotadesk-cli.exe",
  codex: "notNeeded",
  projection: null,
};
let saveConnectionCalls = [];
let setProviderPrefsCalls = [];
let connectProviderCalls = 0;
let verifyMode = "default";
let startupEnabled = false;
let clipboardFail = false;
let copiedText = "";
Object.defineProperty(navigator, "clipboard", {
  configurable: true,
  value: {
    writeText: async (text) => {
      if (clipboardFail) throw Error("clipboard blocked");
      copiedText = text;
    },
  },
});
// Nothing in the first load, and a window that started hidden in the second one.
let panelOpen = sessionStorage.getItem("smoke.reloaded") ? false : null, holdAlive = null;
let drawn = 0;
const drawImage = CanvasRenderingContext2D.prototype.drawImage;
CanvasRenderingContext2D.prototype.drawImage = function (...args) { drawn++; return drawImage.apply(this, args); };
const listeners = {};
let antigravityQuota = {windows:[]};
let claudeForced = [];
const antigravityAnswer = () => ({activity_state:"idle",activity_detail:"",quota:antigravityQuota});
const codexConnection = {id:"fixture-codex",providerId:"codex",optionId:"subscription",displayName:"Codex",billingMode:"subscription",enabled:true};
const claudeSubConnection = {id:"fixture-claude-sub",providerId:"claude",optionId:"subscription",displayName:"Claude Assinatura",billingMode:"subscription",enabled:true};
const claudeApiConnection = {id:"fixture-claude-api",providerId:"claude",optionId:"api",displayName:"Anthropic API",billingMode:"token_metered",enabled:true,hasSecret:true};
const pausedConnection = {id:"fixture-magnific",providerId:"magnific",optionId:"credits",displayName:"Magnific",billingMode:"credits",enabled:true,hasSecret:true};
const creditConnection = {id:"fixture-openrouter",providerId:"openrouter",optionId:"credits",displayName:"OpenRouter",billingMode:"credits",enabled:true,hasSecret:true};
let liveConnections = [codexConnection, claudeSubConnection, claudeApiConnection, pausedConnection, creditConnection];
const fixtureQuota = {checked_at:1797780000,windows:[{label:"Semanal",used_percent:20}]};
window.__TAURI__ = {
  core: { invoke: async (name, args) => {
    if (name==="panel_alive") { const open = panelOpen; if (holdAlive) await holdAlive; return open; }
    if (name==="set_tray_gauges") { tray = args; return; }
    if (name==="hide_panel") panelHideCalls++;
    if (name==="ui_demo_mode") return false;
    if (name==="window_preferences") return {visible_providers:["codex","claude","antigravity","figma","openrouter"]};
    if (name==="set_provider_preferences") {
      if (prefsFail) throw Error("arquivo bloqueado");
      setProviderPrefsCalls.push(args);
      return {provider_order:args.order,visible_providers:args.visibleProviders};
    }
    if (name==="provider_statuses") return {providers:[]};
    if (name==="claude_pending_sessions") return [];
    if (name==="codex_quota") {
      if (readingFails) throw Error("consulta simulada indisponível");
      const on = liveConnections.some(c => c.providerId==="codex" && c.enabled);
      return slowly(on ? fixtureQuota : {windows:[],error:"Adicione e ative uma conexão de assinatura do Codex"});
    }
    if (name==="claude_quota") { claudeForced.push(args.force); if (readingFails) throw Error("sem resposta"); return slowly(claudeQuota); }
    if (name==="antigravity_quota") { if (readingFails) throw Error("sem resposta"); return slowly(antigravityAnswer()); }
    if (name==="provider_connections") return liveConnections;
    if (name==="save_provider_connection") {
      saveConnectionCalls.push(args.connection); lastSecret = args.secret;
      if (holdSave) await holdSave;
      const idx = liveConnections.findIndex(c => c.id === args.connection.id);
      if (idx >= 0) liveConnections[idx] = {...liveConnections[idx], ...args.connection};
      else liveConnections.push({...args.connection, hasSecret: Boolean(args.secret)});
      return args.connection;
    }
    if (name==="set_provider_connection_enabled") {
      enabledCalls.push(args);
      const target = liveConnections.find(c => c.id === args.id);
      if (target) target.enabled = args.enabled;
      return;
    }
    if (name==="remove_provider_connection") {
      liveConnections = liveConnections.filter(c => c.id !== args.id);
      return;
    }
    if (name==="mcp_quota") { const balance = creditBalance; if (holdBalance) await holdBalance; return balance; }
    if (name==="verify_provider_connection") {
      if (verifyMode === "onboarding") {
        const conn = liveConnections.find(c => c.id === args.id);
        if (conn?.providerId === "codex") return {connected:true,message:"5 horas: 35% usado"};
        if (conn?.providerId === "claude" && claudeIsOld) return {connected:false,stale:true,message:"Leitura desatualizada · 5 horas: 30% usado"};
        if (conn?.providerId === "claude") return {connected:false,message:"Nenhuma amostra local do Claude encontrada"};
        if (conn?.providerId === "antigravity") return new Promise(() => {});
      }
      if (holdVerify) await holdVerify;
      return {connected:true,message:"Saldo da conta A lido"};
    }
    if (name==="connect_provider") {
      connectProviderCalls++;
      return new Promise((_, reject)=>{ endLogin = reject; });
    }
    if (name==="open_provider_update_guide") {
      updateGuideCalls.push(args);
      return null;
    }
    if (name==="open_guide") {
      openGuideCalls.push(args);
      return null;
    }
    if (name==="agent_access") {
      agentAccessCalls++;
      const snapshot = structuredClone(agentState);
      const fail = agentReadError;
      if (holdAgentRead) await holdAgentRead;
      if (fail) throw new Error(fail);
      return snapshot;
    }
    if (name==="set_agent_access") {
      setAgentAccessCalls++;
      if (holdAgentSet) await holdAgentSet;
      if (agentSetError) throw new Error(agentSetError);
      agentState.enabled = Boolean(args.enabled);
      return null;
    }
    if (name==="link_codex_account") {
      linkCodexCalls++;
      if (holdAgentLink) await holdAgentLink;
      if (agentLinkError) throw new Error(agentLinkError);
      agentState.codex = "linked";
      return null;
    }
    if (name==="configure_claude_status_line") {
      return "Linha de status configurada no Claude Code.";
    }
    if (name==="local_tools") {
      if (localToolsMode === "fail") throw new Error("command local_tools not found");
      if (localToolsMode === "empty") return [];
      return [
        {id:"claude",found:true},
        {id:"codex",found:false},
        {id:"antigravity",found:true},
      ];
    }
    if (name==="connection_catalog") return [
      {id:"claude",label:"Claude / Anthropic",options:[
        {id:"subscription",label:"Assinatura Claude",billingMode:"subscription",requiresCredential:false},
        {id:"api",label:"Anthropic API",billingMode:"token_metered",requiresCredential:true},
      ]},
      {id:"codex",label:"Codex",options:[{id:"subscription",label:"Assinatura local",billingMode:"subscription",requiresCredential:false}]},
      {id:"antigravity",label:"Antigravity",options:[{id:"subscription",label:"Assinatura Google",billingMode:"subscription",requiresCredential:false}]},
      {id:"openrouter",label:"OpenRouter",options:[{id:"credits",label:"Créditos",billingMode:"credits",requiresCredential:false}]},
    ];
    if (name==="claude_t3_source_enabled") return false;
    if (name==="check_app_update") return {available:false,latest_version:"0.5.1"};
    if (name==="app_diagnostics") return "QuotaDesk 0.5.1\nOS: Windows\nConexões: 4";
    if (name==="usage_history") return sample;
    if (name==="app_build_info") return {version:"0.5.1",target:"Windows x64",channel:"beta",commit:"9a864c2",build_epoch:1797780000,startup_setting_available:true};
    if (name==="startup_is_enabled") return startupEnabled;
    if (name==="startup_set_enabled") { startupEnabled = Boolean(args.enabled); return startupEnabled; }
    if (name==="edge_dock_monitors") return [];
    if (name==="list_monitors") return [];
    return {};
  }},
  event:{ listen: async (name, handler)=>{ listeners[name]=handler; return ()=>{}; } },
  window:{ getCurrentWindow:()=>({}) },
};
const sleep = t=>new Promise(r=>setTimeout(r,t));
const assert = (value,name)=>{ if (!value) throw Error(name); };
const key = (element,key)=>element.dispatchEvent(new KeyboardEvent("keydown",{key,bubbles:true,cancelable:true}));
window.addEventListener("load", async ()=>{
  const $=s=>document.querySelector(s);
  try {
    // Second part, after the page was loaded again: the form comes back, without the key.
    if (sessionStorage.getItem("smoke.reloaded")) {
      for (let i=0;i<60&&!$("#connections-dialog").open&&!issues.length;i++) await sleep(50);
      assert($("#connections-dialog").open,"o formulário não voltou depois da recarga");
      await sleep(100);
      assert($("#connection-name").value==="Conta B"&&$("#connection-workspace").value==="workspace-de-b"&&$("#connection-option").value==="api","o formulário voltou sem o que foi digitado");
      assert($("#connection-secret").value==="","a chave voltou depois da recarga");
      drawn = 0; await sleep(500);
      assert(drawn===0&&$("#refresh-providers").classList.contains("is-paused"),"a janela que nasceu escondida continua desenhando: "+drawn);
      assert(tray?.gauges?.length,"a janela que nasceu escondida não atualizou a bandeja");
      // Until the first answer nobody knows whether the access is on, so the switch waits.
      const waiting = () => $("#agent-access-toggle").getAttribute("aria-disabled")==="true";
      assert(waiting(),"o interruptor aceita clique antes da primeira resposta");
      agentReadError = "sem resposta";
      $("#connections-dialog").close(); listeners["quotadesk:panel-shown"]({});
      if (!$("#settings-dialog").open) $("#settings-open").click();
      await sleep(100);
      assert(!$("#agent-access-error").hidden&&waiting(),"a primeira conferência falhou e o interruptor parece pronto");
      agentReadError = null;
      $("#agent-access-retry").click(); await sleep(80);
      assert($("#agent-access-error").hidden&&!waiting(),"Tentar de novo não liberou o interruptor");
      assert(!issues.length,"erro na página recarregada");
      document.body.dataset.smokeResult="PASS";
      return;
    }
    for(let i=0;i<60&&!$("#settings-dialog").open&&!issues.length;i++){
      $("#settings-open").click(); if(!$("#settings-dialog").open) await sleep(50);
    }
    assert($("#settings-dialog").open,"configurações não abriram");
    // Initial focus must not land on the close X button.
    assert(document.activeElement!==$("#close-settings"),"foco inicial caiu no botão X de Configurações");
    // Settings now opens on Contas (conexoes) by default.
    assert(!$("#settings-page-conexoes").hidden,"Contas oculto ao abrir Configurações");
    assert($("#settings-page-tela-usb").hidden,"Tela USB vazou em Contas");
    assert(!$("#settings-status").textContent.includes("TypeError"),"erro técnico vazou em Configurações: "+$("#settings-status").textContent);

    // Refresh timestamps moved to Contas.
    const lastGood = $("#last-valid-refresh").textContent;
    const lastAttempt = $("#last-refresh").textContent;
    assert(lastGood!=="—"&&lastAttempt!=="—","leituras sem horário");
    assert($("#connection-reading-codex").textContent.includes("Leitura válida"),"leitura inicial sem estado");

    // Multiple accounts of same provider (Claude subscription + API) must both appear without duplicate actions.
    const claudeSubRow = $('[data-connection-id="fixture-claude-sub"]');
    const claudeApiRow = $('[data-connection-id="fixture-claude-api"]');
    assert(claudeSubRow && claudeApiRow,"múltiplas contas do Claude não apareceram em Contas");
    assert(claudeSubRow.querySelectorAll(".account-actions button").length===2,"conta deve ter apenas ação principal e Mais opções");
    assert(claudeSubRow.querySelector(".account-primary-btn")?.textContent==="Verificar agora","ação principal deve ser Verificar agora");

    // Paused Magnific row: Paused pill, "Conexão pausada", no enable toggle, only Remover.
    const pausedRow = $('[data-connection-id="fixture-magnific"]');
    assert(pausedRow?.querySelector(".connection-status-pill")?.textContent==="Pausada","Magnific continua ativa na lista");
    assert(pausedRow.textContent.includes("Conexão pausada"),"texto Conexão pausada ausente na Magnific");
    assert(!pausedRow.querySelector('input[type="checkbox"]'),"conexão pausada não deve ter checkbox de ativar");
    const pausedActions = [...pausedRow.querySelectorAll(".account-actions button")];
    assert(pausedActions.length===1&&pausedActions[0].textContent==="Remover","ações de integração pausada incorretas");

    // Failed refresh must not overwrite last valid reading and must flag stale reading in Contas.
    readingFails = true;
    await sleep(1100);
    $("#refresh-providers").click(); await sleep(100);
    assert($("#last-refresh").textContent!==lastAttempt,"ciclo de consulta não avançou");
    assert($("#last-valid-refresh").textContent===lastGood,"falha substituiu a última leitura válida");
    assert($("#connection-reading-codex").textContent.includes("desatualizada"),"falha não sinalizada na aba Contas");

    // Tab navigation follows the new order: Contas, Cartões, Aparência, Janela, Tela USB, Avisos, Sobre.
    $("#settings-tab-cartoes").click();
    key($("#settings-tab-cartoes"),"ArrowRight");
    assert(document.activeElement===$("#settings-tab-aparencia"),"seta não focou Aparência após Cartões");
    assert(!$("#settings-page-aparencia").hidden&&$("#settings-page-cartoes").hidden,"abas inconsistentes");
    key($("#settings-tab-aparencia"),"ArrowDown");
    assert(document.activeElement===$("#settings-tab-geral"),"seta para baixo não focou Janela");
    assert(!$("#settings-page-geral").hidden,"Janela não abriu");

    // Sobre tab: build info + Copiar diagnóstico (success & fallback).
    $("#settings-tab-sobre").click(); await sleep(100);
    assert($("#build-source").textContent.includes("beta")&&$("#build-source").textContent.includes("9a864c2"),"identificação da build");
    clipboardFail = false;
    $("#copy-diagnostics").click(); await sleep(100);
    assert($("#diagnostics-status").textContent==="Diagnóstico copiado. Nada foi enviado.","confirmação de cópia do diagnóstico incorreta: "+$("#diagnostics-status").textContent);
    assert(copiedText.includes("QuotaDesk 0.5.1")&&$("#diagnostics-fallback").hidden,"diagnóstico não copiado corretamente");
    clipboardFail = true;
    $("#copy-diagnostics").click(); await sleep(100);
    assert(!$("#diagnostics-fallback").hidden,"campo fallback não abriu quando a cópia falhou");
    assert($("#diagnostics-text").readOnly&&$("#diagnostics-text").value.includes("QuotaDesk 0.5.1"),"campo fallback não é readonly ou sem texto");

    // Editor fields by method (workspace & secret hidden for subscription, visible for API, plain Portuguese for OpenRouter).
    $("#settings-tab-conexoes").click(); await sleep(50);
    $("#add-connection-quick").click(); await sleep(100);
    assert($("#connections-dialog").open,"editor de conta não abriu");
    assert(document.activeElement!==$("#close-connections"),"foco inicial no editor caiu no X");
    $("#connection-provider").value = "claude";
    $("#connection-provider").dispatchEvent(new Event("change"));
    assert(getComputedStyle($("#workspace-field")).display==="none","Workspace ID visível em assinatura Claude");
    assert(getComputedStyle($("#secret-field")).display==="none","Chave Admin visível em assinatura Claude");
    $("#connection-option").value = "api";
    $("#connection-option").dispatchEvent(new Event("change"));
    assert(getComputedStyle($("#workspace-field")).display!=="none","Workspace ID oculto em Anthropic API");
    assert(getComputedStyle($("#secret-field")).display!=="none","Chave Admin oculta em Anthropic API");
    $("#connection-provider").value = "openrouter";
    $("#connection-provider").dispatchEvent(new Event("change"));
    assert(getComputedStyle($("#workspace-field")).display==="none","Workspace ID visível em OpenRouter");
    assert(getComputedStyle($("#secret-field")).display==="none","Chave Admin visível em OpenRouter");
    assert($("#save-connection").textContent==="Entrar com OpenRouter no navegador","botão do OpenRouter fora do texto esperado: "+$("#save-connection").textContent);
    $("#cancel-connection").click(); await sleep(100);
    assert($("#settings-dialog").open,"cancelar editor não voltou para Configurações");

    const codexRow = $('[data-connection-id="fixture-codex"]');
    codexRow.querySelector(".account-more-btn").click(); await sleep(50);
    [...document.querySelectorAll("#account-menu button")].find(x=>x.textContent.includes("Desativar")).click(); await sleep(100);
    assert($("#accounts-status").textContent.includes("desativada"),"confirmação ausente ao desativar");
    // Re-enable Codex for subsequent checks.
    $('[data-connection-id="fixture-codex"] .account-primary-btn').click(); await sleep(100);

    $("#close-settings").click();
    const opener=$('[data-provider="codex"] .provider-menu');
    assert(opener,"cartão Codex não encontrado");
    opener.click();
    const first=$("#card-menu button");
    assert(document.activeElement===first,"menu não recebeu foco");
    key(first,"ArrowDown");
    assert(document.activeElement.textContent.includes("Histórico"),"seta no menu não avançou");
    key(document.activeElement,"Escape");
    assert($("#card-menu").hidden&&document.activeElement===opener,"Escape não retornou foco");
    assert(panelHideCalls===0,"Escape consumido pelo menu do cartão ocultou o painel");
    opener.click();
    key(document.activeElement,"Tab");
    assert($("#card-menu").hidden&&document.activeElement===opener,"Tab não devolveu foco para sair do menu");
    key(opener,"ArrowUp");
    assert(document.activeElement.textContent.includes("Ocultar"),"seta para cima não abriu no último item");
    key(document.activeElement,"Escape");
    opener.click();
    [...document.querySelectorAll("#card-menu button")].find(x=>x.textContent.includes("Histórico")).click();
    await sleep(100);
    assert($("#history-dialog").open&&!$("#history-samples").hidden,"tabela de histórico indisponível");
    assert($("#history-sample-rows").children.length===100,"primeira página divergente");
    $("#history-samples").open=true;
    $("#history-samples-next").click();
    assert($("#history-sample-rows").children.length===3,"página seguinte divergente");
    key($("#close-history"),"Escape");
    assert(panelHideCalls===0,"Escape no Histórico ocultou o painel");
    $("#history-dialog").close();
    $("#pending-dialog").showModal();
    key($("#pending-dialog"),"Escape");
    assert(panelHideCalls===0,"Escape em Avisos ocultou o painel");
    $("#pending-dialog").close();
    key(document.body,"Escape");
    assert(panelHideCalls===1,"Escape fora dos diálogos deixou de ocultar o painel");

    // Background readings & tray freshness.
    listeners["quotadesk:panel-hidden"]({});
    readingFails = false;
    fixtureQuota.windows = [{label:"Semanal",used_percent:65}];
    listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(100);
    const codexGauge = () => tray.gauges[0];
    assert(codexGauge().remaining===35&&!codexGauge().stale,"bandeja congelou com o painel oculto");
    assert(tray.tooltip.includes("Codex: 35%"),"dica da bandeja sem o saldo novo: "+tray.tooltip);
    readingFails = true;
    listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(100);
    assert(codexGauge().remaining===35&&codexGauge().stale,"saldo antigo aparece como atual na bandeja");
    assert(!/Codex:[^\n]*restante/.test(tray.tooltip),"dica da bandeja não avisa que o saldo é antigo");

    // OpenRouter login-change race guard in unified Contas tab.
    listeners["quotadesk:background-reading"]({payload:["openrouter"]}); await sleep(100);
    const creditCard = () => $('[data-provider="openrouter"] .provider-limits').textContent;
    const creditRow = () => $('[data-connection-id="fixture-openrouter"]');
    const openCreditMoreAndClick = (text) => {
      creditRow().querySelector(".account-more-btn").click();
      const item = [...document.querySelectorAll("#account-menu button")].find(x=>x.textContent===text);
      assert(item, "item do menu não encontrado: "+text);
      item.click();
    };
    const showsA = () => creditCard().includes("conta A")||tray.tooltip.includes("OpenRouter: 75%")||creditRow().querySelector(".connection-status-pill").textContent==="Conectada";
    $("#settings-open").click(); await sleep(100);
    $("#settings-tab-conexoes").click(); await sleep(100);
    creditRow().querySelector(".account-primary-btn").click(); await sleep(100);
    assert(creditCard().includes("conta A")&&tray.tooltip.includes("OpenRouter: 75%")&&creditRow().querySelector(".connection-status-pill").textContent==="Conectada","saldo da conta A ausente antes da troca");
    openCreditMoreAndClick("Trocar conta"); await sleep(50);
    endLogin("Login recusado"); await sleep(100);
    assert(creditCard().includes("conta A"),"desistir da troca apagou a conta que continua valendo");
    let answerBalance, answerVerify;
    holdBalance = new Promise(r=>{ answerBalance = r; });
    holdVerify = new Promise(r=>{ answerVerify = r; });
    listeners["quotadesk:background-reading"]({payload:["openrouter"]});
    creditRow().querySelector(".account-primary-btn").click(); await sleep(50);
    holdBalance = holdVerify = null;
    openCreditMoreAndClick("Trocar conta"); await sleep(50);
    listeners["quotadesk:login-changing"]({payload:"fixture-openrouter"}); await sleep(50);
    assert(!showsA(),"saldo da conta anterior durante a troca");
    creditBalance = {windows:[],error:"Não foi possível ler os créditos"};
    endLogin("A conta B não respondeu"); await sleep(100);
    assert(!showsA(),"saldo da conta anterior depois da falha");
    const failure = $("#accounts-status").textContent;
    answerBalance(); await sleep(50);
    assert(!showsA(),"resposta atrasada trouxe de volta o saldo da conta anterior");
    answerVerify(); await sleep(100);
    assert(!showsA(),"verificação atrasada trouxe de volta a conta anterior");
    assert(failure.includes("conta B"),"falha da troca sem aviso");

    // --- 3-STEP ONBOARDING TESTS ---
    // A) Reopen when already connected: shows "Já conectada" and does not duplicate connections.
    saveConnectionCalls = [];
    verifyMode = "onboarding";
    $("#reopen-welcome").click(); await sleep(150);
    assert($("#welcome-dialog").open,"assistente não reabriu");
    assert(document.activeElement!==$("#close-welcome"),"foco inicial do assistente caiu no X");
    assert($('[data-welcome-tool="codex"]').textContent.includes("Já conectada"),"Codex já conectado não marcado como Já conectada");
    assert($('[data-welcome-tool="claude"]').textContent.includes("Já conectada"),"Claude já conectado não marcado como Já conectada");
    // X = Configurar depois: does not hide providers and sets dismissed flag.
    setProviderPrefsCalls = [];
    localStorage.removeItem("quotadesk.welcome.dismissed");
    $("#close-welcome").click(); await sleep(50);
    assert(!$("#welcome-dialog").open,"X não fechou assistente");
    assert(localStorage.getItem("quotadesk.welcome.dismissed")==="1","X não marcou configurado depois");
    assert(setProviderPrefsCalls.length===0,"fechar no X ocultou ferramentas indevidamente");

    // B) Fresh onboarding with detection failing (local_tools rejects): none checked, no technical error.
    liveConnections = [];
    localToolsMode = "fail";
    $("#settings-open").click(); await sleep(50);
    $("#reopen-welcome").click(); await sleep(150);
    assert([...document.querySelectorAll('[data-tool-checkbox]')].every(c => !c.checked),"falha na detecção marcou ferramenta indevidamente");
    assert($('[data-welcome-tool="claude"]').textContent.includes("Não foi possível conferir"),"texto de falha na detecção ausente");
    assert(!$("#welcome-dialog").textContent.includes("command local_tools"),"erro técnico vazou no assistente");
    assert($("#welcome-next").disabled,"botão principal habilitado sem nada marcado");
    $("#welcome-skip").click(); await sleep(50);

    // C) Fresh onboarding with mixed detection (claude+antigravity found, codex not found, openrouter unchecked).
    localToolsMode = "mixed"; readingFails = false;
    fixtureQuota.windows = [{label:"5 horas",used_percent:35}];
    saveConnectionCalls = [];
    connectProviderCalls = 0;
    $("#settings-open").click(); await sleep(50);
    $("#reopen-welcome").click(); await sleep(150);
    assert($('[data-tool-checkbox="claude"]').checked && $('[data-tool-checkbox="antigravity"]').checked,"ferramentas encontradas não vieram marcadas");
    assert(!$('[data-tool-checkbox="codex"]').checked && !$('[data-tool-checkbox="openrouter"]').checked,"não encontrada ou OpenRouter vieram marcadas");
    assert($('[data-welcome-tool="codex"] .welcome-guide-btn'),"ferramenta não encontrada sem link de guia");
    assert($("#welcome-next").textContent==="Conectar 2 ferramentas","rótulo com contagem incorreto: "+$("#welcome-next").textContent);

    // Also select Codex + OpenRouter to test all 4 states in Step 2:
    // Codex = success, Claude = failure (setup=update -> Atualizar instalação), Antigravity = slow pending, OpenRouter = browser login on click only.
    claudeQuota = {windows:[],error:"Atualize o Claude Code para ler a cota.",setup:"update",subscription:{windows:[],error:"Atualize o Claude Code para ler a cota.",setup:"update"}};
    $('[data-tool-checkbox="codex"]').click();
    $('[data-tool-checkbox="openrouter"]').click();
    assert($("#welcome-next").textContent==="Conectar 4 ferramentas","contagem não atualizou");
    $("#welcome-next").click(); await sleep(200);
    assert(connectProviderCalls===0,"OpenRouter abriu login sem clique explícito");
    assert($('[data-verify-tool="codex"]').textContent.includes("5 horas: 35% usado"),"resultado real do Codex ausente: "+$('[data-verify-tool="codex"]').textContent);
    // The assistant shows the reading of now, on both steps, and not the one it confirmed.
    const codexState = () => $('.provider[data-provider="codex"]').dataset.freshness;
    const showAgain = async () => { listeners["quotadesk:panel-shown"]({}); await sleep(120); };
    assert($('[data-verify-tool="codex"]').dataset.verifyState==="ok"&&codexState()==="live","leitura do Codex não confirmada");
    readingFails = true; await showAgain();
    assert(codexState()==="stale","falha não marcou o cartão como antigo");
    assert($('[data-verify-tool="codex"]').dataset.verifyState==="old"&&$('[data-verify-tool="codex"]').textContent.includes("Leitura desatualizada"),"assistente ainda confirma a leitura antiga: "+$('[data-verify-tool="codex"]').textContent);
    assert($('[data-verify-tool="antigravity"]').dataset.verifyState==="checking","leitura lenta não ficou em andamento");
    const claudeAction = $('[data-verify-tool="claude"] .welcome-row-action');
    assert(claudeAction?.textContent==="Atualizar instalação","Claude com setup=update não ofereceu Atualizar instalação: "+claudeAction?.textContent);
    updateGuideCalls = [];
    claudeAction.click(); await sleep(80);
    assert(updateGuideCalls.length===1&&updateGuideCalls[0].provider==="claude","open_provider_update_guide não foi chamado para o Claude");
    const loginButton = $('[data-verify-tool="openrouter"] .welcome-row-action');
    assert(loginButton?.textContent==="Entrar no navegador","OpenRouter sem ação Entrar no navegador");
    // The seconds go by without redrawing the rows: a click or the focus on a button is not lost.
    loginButton.focus(); await sleep(6200);
    assert(/\d+ s/.test($('[data-verify-tool="antigravity"]').textContent),"tempo da leitura lenta não aparece");
    assert(loginButton.isConnected && document.activeElement===loginButton,"o relógio da leitura recriou o botão em foco");

    // Failure + slow check + OpenRouter must NOT block advancing to Step 3.
    assert(!$("#welcome-next").disabled,"falha ou leitura lenta bloqueou o avanço");
    $("#welcome-next").click(); await sleep(150);
    assert(!$("#welcome-step-3").hidden,"passo 3 não abriu");
    const codexSummary = () => $('#welcome-summary-list [data-verify-tool="codex"]').textContent;
    assert(codexSummary().includes("Leitura desatualizada"),"resumo confirma a leitura antiga: "+codexSummary());
    readingFails = false; fixtureQuota.windows = [{label:"5 horas",used_percent:36}]; await showAgain();
    assert(codexSummary().includes("5 horas: 36% usado")&&!codexSummary().includes("desatualizada"),"resumo não acompanhou a leitura nova: "+codexSummary());
    readingFails = true; await showAgain();
    assert(codexSummary().includes("Leitura desatualizada"),"resumo não acompanhou a falha: "+codexSummary());
    readingFails = false;
    assert($("#welcome-step-3").textContent.includes("perto do relógio"),"aviso do ícone perto do relógio ausente");
    assert(!$("#welcome-startup-toggle").disabled,"interruptor Iniciar com o Windows desabilitado no passo 3");
    $("#welcome-startup-toggle").click(); await sleep(100);
    assert(startupEnabled===true,"Iniciar com o Windows não salvou no passo 3");

    // Finish Step 3: saves only chosen visible_providers.
    setProviderPrefsCalls = [];
    $("#welcome-next").click(); await sleep(100);
    assert(!$("#welcome-dialog").open,"Abrir o painel não fechou assistente");
    assert(setProviderPrefsCalls.length===1,"visible_providers não foi salvo ao concluir");
    assert([...setProviderPrefsCalls[0].visibleProviders].sort().join()==="antigravity,claude,codex,figma,openrouter","ferramentas escolhidas erradas, ou o Figma foi ocultado: "+setProviderPrefsCalls[0].visibleProviders);

    // Reopening after finishing must NOT duplicate connections on Step 2.
    const countBeforeReopen = saveConnectionCalls.length;
    $("#settings-open").click(); await sleep(50);
    $("#reopen-welcome").click(); await sleep(150);
    $("#welcome-next").click(); await sleep(150);
    assert(saveConnectionCalls.length===countBeforeReopen,"reabrir duplicou conexões existentes");

    $("#welcome-skip").click(); await sleep(50);

    // Claude without setup falls back to Tentar de novo (never Configurar linha de status), and Contas shows Atualizar instalação on setup.
    claudeQuota = {windows:[]};
    $("#settings-open").click(); await sleep(50);
    $("#reopen-welcome").click(); await sleep(150);
    for (const box of document.querySelectorAll("[data-tool-checkbox]")) if (box.checked !== (box.dataset.toolCheckbox==="claude")) box.click();
    $("#welcome-next").click(); await sleep(120);
    assert($('[data-verify-tool="claude"] .welcome-row-action')?.textContent==="Tentar de novo","Claude sem setup não ofereceu Tentar de novo");
    claudeQuota = {windows:[],error:"Instale o Claude Code.",setup:"install",subscription:{windows:[],error:"Instale o Claude Code.",setup:"install"}};
    await showAgain();
    assert($('[data-verify-tool="claude"] .welcome-row-action')?.textContent==="Atualizar instalação","Claude com setup=install não mudou para Atualizar instalação");
    $("#welcome-skip").click(); await sleep(50);
    $("#settings-open").click(); await sleep(80);
    const claudeSubRowSetup = $('[data-provider-id="claude"] .account-primary-btn');
    assert(claudeSubRowSetup?.textContent==="Atualizar instalação","linha do Claude em Contas com setup não virou Atualizar instalação: "+claudeSubRowSetup?.textContent);
    $('[data-provider-id="claude"] .account-more-btn').click(); await sleep(40);
    const claudeMenuTexts = [...document.querySelectorAll("#account-menu button")].map(b => b.textContent);
    assert(claudeMenuTexts.includes("Usar cota do T3 Code")&&claudeMenuTexts.includes("Configurar linha de status"),"opções do menu do Claude sumiram: "+claudeMenuTexts.join(", "));
    $("#close-settings").click(); await sleep(40);
    claudeQuota = {windows:[]};

    // The login ends after the assistant was closed: the card shows the outcome, not the wait.
    liveConnections = [];
    $("#settings-open").click(); await sleep(50);
    $("#reopen-welcome").click(); await sleep(150);
    for (const box of document.querySelectorAll("[data-tool-checkbox]")) if (box.checked !== (box.dataset.toolCheckbox==="openrouter")) box.click();
    $("#welcome-next").click(); await sleep(100);
    $('[data-verify-tool="openrouter"] .welcome-row-action').click(); await sleep(50);
    listeners["quotadesk:login-changing"]({payload:liveConnections[0].id}); await sleep(20);
    const creditText = () => $('.provider[data-provider="openrouter"]').innerText;
    assert(creditText().includes("Troca de conta"),"espera do login não aparece no cartão");
    $("#welcome-next").click(); await sleep(50);
    assert($("#welcome-summary-list").textContent.includes("segundo plano"),"resumo não diz que o login continua");
    $("#welcome-next").click(); await sleep(100);
    creditBalance = {checked_at:1797780000,windows:[{label:"Créditos",used_percent:25,amount:"US$ 40 conta C"}]};
    endLogin("login cancelado"); await sleep(100);
    assert(creditText().includes("conta C"),"login encerrado depois do assistente deixou o cartão em espera: "+creditText());

    // An old reading is a working account, not a setup left unfinished.
    claudeIsOld = true;
    const oldClaude = {stale:true,checked_at:1797780000,windows:[{label:"5 horas",used_percent:30}]};
    claudeQuota = {...oldClaude,subscription:oldClaude};
    $("#settings-open").click(); await sleep(50);
    $("#reopen-welcome").click(); await sleep(150);
    for (const box of document.querySelectorAll("[data-tool-checkbox]")) if (box.checked !== (box.dataset.toolCheckbox==="claude")) box.click();
    $("#welcome-next").click(); await sleep(100);
    assert($('[data-verify-tool="claude"]').textContent.includes("Conectada, leitura antiga"),"leitura antiga tratada como falha: "+$('[data-verify-tool="claude"]').textContent);
    $("#welcome-next").click(); await sleep(50);
    assert(/Leitura desatualizada.*Conectada/.test($("#welcome-summary-list").textContent),"resumo diz que a conta com leitura antiga não está conectada");
    $("#close-welcome").click(); await sleep(50);
    claudeIsOld = false; claudeQuota = {windows:[]};

    // Going back and forward while a connection is still being saved must not create it twice.
    liveConnections = []; saveConnectionCalls = [];
    let releaseSave; holdSave = new Promise((done)=>{ releaseSave = done; });
    $("#settings-open").click(); await sleep(50);
    $("#reopen-welcome").click(); await sleep(150);
    for (const box of document.querySelectorAll("[data-tool-checkbox]")) if (box.checked !== (box.dataset.toolCheckbox==="claude")) box.click();
    $("#welcome-next").click(); await sleep(30);
    $("#welcome-back").click(); await sleep(30);
    $("#welcome-next").click(); await sleep(30);
    releaseSave(); holdSave = null; await sleep(100);
    assert(saveConnectionCalls.length===1,"voltar e avançar criou contas repetidas: "+saveConnectionCalls.length);
    assert($('[data-verify-tool="claude"]').dataset.verifyState==="error","segunda passagem não mostrou o resultado");
    $("#welcome-skip").click(); await sleep(50);

    // A slow browser login may not close another form opened meanwhile.
    $("#settings-open").click(); await sleep(50);
    $("#add-connection-quick").click(); await sleep(50);
    const choose = (id, value) => { $(id).value = value; $(id).dispatchEvent(new Event("change")); };
    choose("#connection-provider","openrouter");
    $("#save-connection").click(); await sleep(50);
    $("#cancel-connection").click(); await sleep(50);
    $("#add-connection-quick").click(); await sleep(50);
    choose("#connection-provider","claude");
    $("#connection-name").value = "Em edição";
    assert(!$("#save-connection").disabled,"login em espera deixou o novo formulário travado");
    endLogin("login cancelado"); await sleep(100);
    assert($("#connections-dialog").open && $("#connection-name").value==="Em edição","login encerrado fechou outro formulário");
    $("#cancel-connection").click(); await sleep(50);

    // --- ACCOUNTS CHANGED WHILE SOMETHING IS STILL RUNNING ---
    verifyMode = "default"; readingFails = false;
    const antigravityConnection = {id:"fixture-antigravity",providerId:"antigravity",optionId:"subscription",displayName:"Antigravity",billingMode:"subscription",enabled:true};
    liveConnections = [codexConnection, claudeSubConnection, claudeApiConnection, antigravityConnection].map(c => ({...c, enabled:true}));
    const now = Math.floor(Date.now()/1000);
    const seventyTwo = {checked_at:now,windows:[{label:"5 horas",used_percent:72}]};
    fixtureQuota.checked_at = now; fixtureQuota.windows = seventyTwo.windows;
    claudeQuota = {...seventyTwo, subscription:seventyTwo};
    antigravityQuota = seventyTwo;
    const cardOf = id => $('.provider[data-provider="'+id+'"]');
    const rowOf = id => $('[data-connection-id="'+id+'"]');
    const menuOf = (id, text) => { rowOf(id).querySelector(".account-more-btn").click(); [...document.querySelectorAll("#account-menu button")].find(x=>x.textContent===text).click(); };
    listeners["quotadesk:panel-shown"]({}); await sleep(100);
    if ($("#settings-dialog").open) $("#close-settings").click();
    $("#settings-open").click(); await sleep(100);
    for (const id of ["codex","claude","antigravity"]) {
      const shown = $('.provider-setting-row[data-provider-id="'+id+'"] .switch');
      if (shown.getAttribute("aria-pressed")==="false") { shown.click(); await sleep(50); }
    }
    $("#settings-tab-conexoes").click(); await sleep(100);
    for (const [provider, id] of [["codex","fixture-codex"],["claude","fixture-claude-sub"],["antigravity","fixture-antigravity"]]) {
      assert(cardOf(provider).textContent.includes("72%"),provider+": leitura inicial ausente: "+cardOf(provider).textContent);
      let answerOld; holdQuota = new Promise(r=>{ answerOld = r; });
      $("#refresh-providers").disabled = false; $("#refresh-providers").click(); await sleep(30);
      holdQuota = null;
      const before = [claudeQuota, antigravityQuota];
      claudeQuota = {windows:[],error:"Adicione e ative uma conexão do Claude / Anthropic"};
      antigravityQuota = {windows:[],error:"Adicione e ative uma conexão local do Antigravity"};
      menuOf(id, "Desativar conta"); await sleep(60);
      assert(!cardOf(provider).textContent.includes("72%"),provider+": saldo continua depois de desativar a conta");
      answerOld(); await sleep(60);
      assert(!cardOf(provider).textContent.includes("72%"),provider+": resposta atrasada trouxe de volta o saldo da conta desativada");
      assert(cardOf(provider).dataset.freshness!=="live"&&!tray.tooltip.match(new RegExp(provider+": 28%","i")),provider+": conta desativada aparece como atual");
      // Turned on again with another login: only its number, never the one from before.
      const fortyOne = {checked_at:now,windows:[{label:"5 horas",used_percent:41}]};
      [claudeQuota, antigravityQuota] = [{...fortyOne, subscription:fortyOne}, fortyOne];
      fixtureQuota.windows = fortyOne.windows;
      let answerNew; holdQuota = new Promise(r=>{ answerNew = r; });
      rowOf(id).querySelector(".account-primary-btn").click(); await sleep(60);
      assert(!cardOf(provider).textContent.includes("72%")&&cardOf(provider).dataset.freshness!=="live",provider+": reativar mostrou o saldo anterior enquanto lia");
      answerNew(); holdQuota = null; await sleep(60);
      assert(cardOf(provider).textContent.includes("41%"),provider+": reativar não trouxe a leitura nova: "+cardOf(provider).textContent);
      [claudeQuota, antigravityQuota] = before; fixtureQuota.windows = seventyTwo.windows;
      $("#refresh-providers").disabled = false; $("#refresh-providers").click(); await sleep(60);
    }

    // Two readings of the same account: the answer that left the app first may arrive last.
    const readingOf = (used, sequence) => {
      const quota = {checked_at:now,windows:[{label:"5 horas",used_percent:used}],...(sequence&&{sequence})};
      fixtureQuota.windows = quota.windows; fixtureQuota.sequence = sequence;
      antigravityQuota = quota; claudeQuota = {...quota,subscription:quota};
    };
    const refresh = async () => { $("#refresh-providers").disabled = false; $("#refresh-providers").click(); await sleep(60); };
    for (const [older, newer] of [[undefined, undefined], [101, 102]]) {
      let answerOld; holdQuota = new Promise(r=>{ answerOld = r; });
      readingOf(72, older); await refresh();
      holdQuota = null; readingOf(95, newer); await refresh();
      answerOld(); await sleep(60);
      for (const id of ["codex","claude","antigravity"]) {
        assert(cardOf(id).textContent.includes("95%")&&!cardOf(id).textContent.includes("72%"),id+": resposta antiga substituiu a mais nova");
      }
      assert(!/28%/.test(tray.tooltip)&&/5%/.test(tray.tooltip),"bandeja com a resposta antiga: "+tray.tooltip);
    }
    // A long reading ends with a newer number than the quick answer given while it ran.
    {
      let endLong; holdQuota = new Promise(r=>{ endLong = r; });
      readingOf(63, 104); await refresh();
      holdQuota = null; readingOf(95, 103); await refresh();
      endLong(); await sleep(60);
      for (const id of ["codex","claude","antigravity"]) assert(cardOf(id).textContent.includes("63%"),id+": leitura nova descartada por ter sido pedida antes");
    }
    // A failure in between: the answer asked before it only counts after asking again.
    {
      let number = 200;
      for (const [asked, now, expected] of [[72, 98, "98%"], [72, 72, "72%"]]) {
        let answerOld; holdQuota = new Promise(r=>{ answerOld = r; });
        readingOf(asked, ++number); await refresh();
        holdQuota = null; readingFails = true; await refresh();
        for (const id of ["codex","claude","antigravity"]) assert(cardOf(id).dataset.freshness==="stale",id+": falha não marcou a leitura como antiga");
        readingFails = false; readingOf(now, ++number);
        answerOld(); await sleep(80);
        for (const id of ["codex","claude","antigravity"]) {
          assert(cardOf(id).textContent.includes(expected)&&cardOf(id).dataset.freshness==="live",id+": resposta anterior à falha não foi confirmada: "+cardOf(id).textContent);
        }
        readingOf(95, ++number); await refresh();
      }
    }
    fixtureQuota.sequence = undefined;

    // The groups of Antigravity are parts of the same reading: changing the group never revives it.
    {
      const picker = () => cardOf("antigravity").querySelector(".provider-group-picker");
      const next = () => picker().querySelectorAll("button")[1].click();
      const grouped = {checked_at:now,sequence:900,windows:[{group:"Gemini",label:"Gemini · 5 horas",used_percent:72},{group:"Claude",label:"Claude · 5 horas",used_percent:33}]};
      antigravityQuota = grouped; await refresh();
      const start = cardOf("antigravity").textContent.includes("72%") ? ["72%","33%"] : ["33%","72%"];
      assert(!picker().hidden&&!cardOf("antigravity").textContent.includes(start[1]),"grupos misturados no cartão");
      next(); assert(cardOf("antigravity").textContent.includes(start[1])&&cardOf("antigravity").dataset.freshness==="live","trocar de grupo não mostrou o outro");
      readingFails = true; await refresh(); readingFails = false;
      next(); next(); next();
      assert(cardOf("antigravity").dataset.freshness==="stale"&&cardOf("antigravity").textContent.includes("Desatualizada"),"trocar de grupo depois da falha mostrou a leitura como atual");
      assert(!tray.gauges.some(g=>g.remaining===28&&!g.stale)&&!tray.gauges.some(g=>g.remaining===67&&!g.stale),"bandeja com grupo antigo como atual");
      antigravityQuota = {windows:[],error:"Adicione e ative uma conexão local do Antigravity"};
      menuOf("fixture-antigravity","Desativar conta"); await sleep(60);
      assert(picker().hidden,"seletor de grupos continua depois de desativar a conta");
      next(); await sleep(20);
      assert(!/72%|33%/.test(cardOf("antigravity").textContent)&&cardOf("antigravity").dataset.freshness!=="live","trocar de grupo trouxe de volta a conta desativada");
      antigravityQuota = {...seventyTwo,sequence:undefined};
      rowOf("fixture-antigravity").querySelector(".account-primary-btn").click(); await sleep(60);
    }

    // A new API key: the cost of the previous one leaves at once, the plan limits stay.
    const costOf = amount => ({checked_at:now,windows:[{label:"Custo da API",used_percent:0,amount}]});
    const withCost = amount => ({...seventyTwo,sequence:undefined,windows:[...seventyTwo.windows,...costOf(amount).windows],subscription:seventyTwo,accounts:{"fixture-claude-api":costOf(amount)}});
    claudeQuota = withCost("US$ 456,00"); await refresh();
    assert(cardOf("claude").textContent.includes("456"),"custo da API ausente");
    assert(rowOf("fixture-claude-api").querySelector(".connection-status-pill").textContent==="Conectada","conta de API com custo lido não aparece como conectada");
    let answerCost; holdQuota = new Promise(r=>{ answerCost = r; });
    menuOf("fixture-claude-api","Editar conta"); await sleep(60);
    $("#connection-secret").value = "outra-chave"; claudeQuota = withCost("US$ 7,00");
    $("#save-connection").click(); await sleep(100);
    assert(lastSecret==="outra-chave","chave nova não foi enviada");
    assert(!cardOf("claude").textContent.includes("456"),"custo da chave anterior continua no cartão");
    assert(cardOf("claude").textContent.includes("72%"),"trocar a chave da API apagou os limites da assinatura");
    assert(rowOf("fixture-claude-api").querySelector(".connection-status-pill").textContent!=="Conectada","conta de API aparece conectada antes de ler com a chave nova");
    answerCost(); holdQuota = null; await sleep(60);
    assert(cardOf("claude").textContent.includes("US$ 7,00"),"custo da chave nova não apareceu");

    // What was verified by hand is the reading on the card: it gets old and goes away with it.
    {
      const apiRow = () => rowOf("fixture-claude-api").textContent + $("#accounts-status").textContent;
      const apiPill = () => rowOf("fixture-claude-api").querySelector(".connection-status-pill").textContent;
      const apiButton = () => rowOf("fixture-claude-api").querySelector(".account-primary-btn");
      claudeQuota = withCost("US$ 456,00"); claudeForced = [];
      apiButton().focus(); apiButton().click(); await sleep(60);
      assert(apiPill()==="Conectada"&&document.activeElement===apiButton(),"verificar não atualizou a linha, ou perdeu o foco");
      assert(claudeForced.length===1&&claudeForced[0]===false,"verificar consultou a API duas vezes: "+claudeForced);
      assert(!apiRow().includes("456"),"valor lido copiado para fora do cartão");
      const old = {...costOf("US$ 456,00"),stale:true,error:"sem resposta"};
      claudeQuota = {...withCost("US$ 456,00"),stale:true,accounts:{"fixture-claude-api":old}}; await refresh();
      assert(apiPill()==="Desatualizada","custo antigo aparece como "+apiPill());
      holdQuota = new Promise(()=>{});
      menuOf("fixture-claude-api","Desativar conta"); await sleep(60);
      assert(apiPill()==="Desativada"&&!cardOf("claude").textContent.includes("456"),"custo continua depois de desativar");
      apiButton().click(); await sleep(60);
      assert(apiPill()==="Ativa"&&!cardOf("claude").textContent.includes("456"),"reativar mostrou a verificação anterior: "+apiPill());
      holdQuota = null; claudeQuota = withCost("US$ 7,00"); await refresh();
    }

    // Two credit accounts: the one that works does not speak for the other.
    const secondCredit = {...creditConnection,id:"fixture-openrouter-b",displayName:"OpenRouter B"};
    liveConnections = [...liveConnections, {...creditConnection}, secondCredit];
    const creditA = {checked_at:now,windows:[{label:"Créditos",used_percent:25,amount:"US$ 9"}]};
    creditBalance = {...creditA,error:"Leitura indisponível",accounts:{[creditConnection.id]:creditA,[secondCredit.id]:{windows:[],error:"O login do OpenRouter venceu ou foi revogado",setup:"signIn"}}};
    $("#close-settings").click(); $("#settings-open").click(); await sleep(100);
    $("#settings-tab-conexoes").click(); await sleep(50); await refresh();
    const pillOf = id => rowOf(id).querySelector(".connection-status-pill").textContent;
    for (const again of [false, true]) {
      assert(pillOf(creditConnection.id)==="Conectada"&&rowOf(creditConnection.id).textContent.includes("Leitura válida"),"conta de créditos que funciona aparece como "+pillOf(creditConnection.id));
      assert(pillOf(secondCredit.id)==="Login vencido"&&!/Leitura válida|última válida/.test(rowOf(secondCredit.id).textContent),"conta sem leitura usa a da outra: "+rowOf(secondCredit.id).textContent);
      if (!again) await refresh();
    }
    // The second one answers: the same button, with the focus, stops asking for another login.
    {
      const button = rowOf(secondCredit.id).querySelector(".account-primary-btn");
      assert(button.textContent==="Reconectar","login vencido não oferece novo login");
      button.focus();
      creditBalance = {...creditA,accounts:{[creditConnection.id]:creditA,[secondCredit.id]:creditA}}; await refresh();
      assert(pillOf(secondCredit.id)==="Conectada"&&button.isConnected&&button.textContent==="Verificar agora"&&document.activeElement===button,"conta conectada ainda oferece "+button.textContent);
      const logins = connectProviderCalls; button.click(); await sleep(60);
      assert(connectProviderCalls===logins&&button.textContent==="Verificar agora","verificar abriu outro login");
    }
    liveConnections = liveConnections.filter(c=>c.providerId!=="openrouter");

    // The API cost must not make the subscription look connected, nor its old cost make it old.
    claudeQuota = {checked_at:now,windows:[{label:"Custo da API",used_percent:0,amount:"US$ 3"}],error:"Nenhuma amostra local",subscription:{windows:[],error:"Nenhuma amostra local",stale:false}};
    $("#refresh-providers").click(); await sleep(100);
    const subPill = () => rowOf("fixture-claude-sub").querySelector(".connection-status-pill").textContent;
    assert(subPill()==="Sem leitura","assinatura sem cota aparece como "+subPill());
    assert(!rowOf("fixture-claude-sub").textContent.includes("Leitura válida"),"assinatura usa o horário do custo da API");
    claudeQuota = {checked_at:now-9000,stale:true,windows:[...seventyTwo.windows,{label:"Custo da API",used_percent:0,amount:"US$ 3"}],error:"Custo da API: sem resposta",subscription:seventyTwo};
    $("#refresh-providers").click(); await sleep(100);
    assert(subPill()==="Conectada","custo antigo da API marcou a assinatura como "+subPill());

    // Only the samples of the desktop app come without a reset time: then the card offers the exact number.
    const claudeMenu = async windows => {
      const quota = {checked_at:now,windows}; claudeQuota = {...quota,subscription:quota};
      $("#refresh-providers").disabled = false; $("#refresh-providers").click(); await sleep(60);
      cardOf("claude").querySelector(".provider-menu").click();
      const text = $("#card-menu").textContent; key(document.activeElement,"Escape");
      return text;
    };
    assert((await claudeMenu([{label:"5 horas",used_percent:30}])).includes("Como ter a cota exata"),"amostra do app Claude sem o caminho para a cota exata");
    assert(!(await claudeMenu([{label:"5 horas",used_percent:30,resets_at:now+3600}])).includes("Como ter a cota exata"),"leitura exata ainda pede a cota exata");

    // A message about the previous OpenRouter account goes away with it.
    $("#accounts-status").textContent = "Saldo da conta A lido";
    listeners["quotadesk:login-changing"]({payload:"fixture-openrouter"}); await sleep(20);
    assert(!$("#accounts-status").textContent.includes("conta A"),"aviso da conta anterior continua em Contas");

    // Fields of another method are neither kept nor sent.
    $("#add-connection-quick").click(); await sleep(50);
    choose("#connection-provider","claude"); choose("#connection-option","api");
    $("#connection-secret").value = "chave-ficticia"; $("#connection-workspace").value = "workspace-ficticio";
    choose("#connection-option","subscription");
    // Saving A, closing it and opening B: the end of A may not touch B.
    let endSave; holdSave = new Promise(r=>{ endSave = r; });
    $("#save-connection").click(); await sleep(30);
    assert(lastSecret===null&&saveConnectionCalls.at(-1).workspaceId===null,"campos ocultos foram enviados");
    $("#cancel-connection").click(); await sleep(50);
    $("#add-connection-quick").click(); await sleep(50);
    choose("#connection-provider","claude"); choose("#connection-option","api");
    $("#connection-name").value = "Conta B"; $("#connection-name").dispatchEvent(new Event("input",{bubbles:true}));
    $("#connection-secret").value = "chave-de-b"; $("#connection-workspace").value = "workspace-de-b";
    endSave(); holdSave = null; await sleep(100);
    assert($("#connections-dialog").open&&$("#connection-name").value==="Conta B"&&$("#connection-secret").value==="chave-de-b"&&!$("#save-connection").disabled,"salvar A alterou o formulário de B");
    // What a reload would bring back, never with the key.
    const draft = sessionStorage.getItem("quotadesk.editor.draft") ?? "";
    assert(draft.includes("Conta B")&&!draft.includes("chave-de-b"),"rascunho do formulário incorreto: "+draft);
    $("#cancel-connection").click();
    assert(sessionStorage.getItem("quotadesk.editor.draft")===null,"rascunho continuou depois de fechar");
    // The browser tells the closing later; it may not touch a form opened at once.
    $("#add-connection-quick").click();
    choose("#connection-provider","claude"); choose("#connection-option","api");
    $("#connection-secret").value = "chave-de-c";
    await sleep(150);
    assert($("#connections-dialog").open&&$("#connection-secret").value==="chave-de-c","o fechamento atrasado limpou o formulário seguinte");
    $("#cancel-connection").click(); await sleep(50);

    // The assistant creates the subscription; an API account turned off on purpose stays off.
    liveConnections = [{...claudeApiConnection, enabled:false}];
    saveConnectionCalls = []; enabledCalls = [];
    if (!$("#settings-dialog").open) { $("#settings-open").click(); await sleep(50); }
    $("#reopen-welcome").click(); await sleep(150);
    for (const box of document.querySelectorAll("[data-tool-checkbox]")) if (box.checked !== (box.dataset.toolCheckbox==="claude")) box.click();
    $("#welcome-next").click(); await sleep(100);
    assert(enabledCalls.length===0&&!liveConnections.find(c=>c.optionId==="api").enabled,"o assistente religou a conta de API");
    assert(saveConnectionCalls.length===1&&saveConnectionCalls[0].optionId==="subscription","o assistente não criou a assinatura");

    // Preferences that could not be saved keep the assistant open, and a second try works.
    $("#welcome-next").click(); await sleep(50);
    localStorage.removeItem("quotadesk.welcome.dismissed");
    prefsFail = true;
    $("#welcome-next").click(); await sleep(60);
    assert($("#welcome-dialog").open&&!$("#welcome-next").disabled&&$("#welcome-status").textContent.includes("Não foi possível salvar"),"falha ao salvar fechou o assistente");
    assert(localStorage.getItem("quotadesk.welcome.dismissed")===null,"assistente marcado como concluído sem salvar");
    prefsFail = false;
    $("#welcome-next").click(); await sleep(60);
    assert(!$("#welcome-dialog").open&&localStorage.getItem("quotadesk.welcome.dismissed")==="1","segunda tentativa não concluiu o assistente");

    // --- AGENT ACCESS ("Cotas para agentes") ---
    {
      if ($("#settings-dialog").open) $("#close-settings").click();
      await sleep(50);
      // No calls while Settings is closed, on another tab, or while panel is hidden.
      const callsClosed = agentAccessCalls;
      listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(60);
      assert(agentAccessCalls===callsClosed,"agent_access foi chamado com Configurações fechadas");

      $("#settings-open").click(); await sleep(80);
      $("#settings-tab-sobre").click(); await sleep(40);
      const callsOtherTab = agentAccessCalls;
      listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(60);
      assert(agentAccessCalls===callsOtherTab,"agent_access foi chamado fora da aba Contas");

      $("#settings-tab-conexoes").click(); await sleep(80);
      assert(agentAccessCalls===callsOtherTab+1,"abrir aba Contas não consultou agent_access");
      listeners["quotadesk:panel-hidden"]({}); await sleep(20);
      const callsHidden = agentAccessCalls;
      listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(60);
      assert(agentAccessCalls===callsHidden,"agent_access foi chamado com painel oculto");
      listeners["quotadesk:panel-shown"]({}); await sleep(80);

      // Enable fails: stays Desligado, explains in #accounts-status, keeps focus on switch.
      const toggle = $("#agent-access-toggle");
      agentSetError = "O arquivo access.json está inválido.";
      toggle.focus();
      toggle.click(); await sleep(80);
      assert(toggle.getAttribute("aria-pressed")==="false"&&toggle.textContent==="Desligado"&&$("#agent-access-details").hidden,"falha ao ligar deixou interruptor ligado");
      assert($("#accounts-status").textContent.includes("access.json"),"falha ao ligar sem explicação: "+$("#accounts-status").textContent);
      assert(document.activeElement===toggle,"falha ao ligar perdeu o foco do interruptor");
      agentSetError = null;

      // Enable succeeds + repeated click while busy is ignored + focus preserved.
      let releaseSet; holdAgentSet = new Promise(r => { releaseSet = r; });
      setAgentAccessCalls = 0;
      agentState.codex = "different";
      const expires_at = new Date(Date.now() + 600_000).toISOString();
      agentState.projection = {
        collector: "active",
        routes: [
          {id:"openrouter:local",limits:[{window:"balance",state:"fresh",remaining:12.34,unit:"usd",expires_at}]},
          {id:"codex:local",limits:[{window:"5h",state:"fresh",remaining:68.9,unit:"percent",expires_at},{window:"7d",state:"fresh",remaining:95.2,unit:"percent",expires_at}]},
        ],
      };
      toggle.focus();
      toggle.click(); await sleep(20);
      assert(toggle.getAttribute("aria-disabled")==="true"&&document.activeElement===toggle,"interruptor sem aria-disabled ou perdeu foco durante a ação");
      toggle.click(); await sleep(20);
      assert(setAgentAccessCalls===1,"clique repetido chamou set_agent_access duas vezes");
      releaseSet(); holdAgentSet = null; await sleep(100);
      assert(toggle.getAttribute("aria-pressed")==="true"&&toggle.textContent==="Ligado"&&!$("#agent-access-details").hidden,"ligar com sucesso não abriu a seção");
      assert(toggle.getAttribute("aria-disabled")!=="true"&&document.activeElement===toggle,"foco não ficou no interruptor depois de ligar");
      const routeIds = [...document.querySelectorAll("#agent-access-routes li")].map(li => li.dataset.agentRoute);
      assert(routeIds.join()==="codex:local,openrouter:local","ordem das rotas errada: "+routeIds.join());
      const codexLinkBtn = $('[data-agent-route="codex:local"] .agent-route-action');
      assert(codexLinkBtn&&!codexLinkBtn.hidden&&codexLinkBtn.textContent==="Vincular esta conta","botão de vincular Codex ausente");

      // Link Codex + repeated click while busy + focus moves to switch when button disappears.
      let releaseLink; holdAgentLink = new Promise(r => { releaseLink = r; });
      linkCodexCalls = 0;
      codexLinkBtn.focus();
      codexLinkBtn.click(); await sleep(20);
      assert(codexLinkBtn.getAttribute("aria-disabled")==="true"&&document.activeElement===codexLinkBtn,"Vincular perdeu foco ou sem aria-disabled");
      codexLinkBtn.click(); await sleep(20);
      assert(linkCodexCalls===1,"clique repetido chamou link_codex_account duas vezes");
      releaseLink(); holdAgentLink = null; await sleep(100);
      assert(codexLinkBtn.hidden&&$('[data-agent-route="codex:local"] .agent-route-value').textContent==="5 h 68% · semana 95%","vincular não atualizou a linha do Codex");
      assert(document.activeElement===toggle,"foco não foi para o interruptor quando Vincular sumiu");

      // Background reading updates text in place without dropping focus or closing an open account menu.
      const copyBtn = $("#agent-access-copy");
      copyBtn.focus();
      agentState.projection.routes[1].limits[0].remaining = 64.0;
      listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(80);
      assert($('[data-agent-route="codex:local"] .agent-route-value').textContent==="5 h 64% · semana 95%","leitura em segundo plano não atualizou a lista");
      assert(copyBtn.isConnected&&document.activeElement===copyBtn,"redesenhar perdeu o foco do botão Copiar");
      const anyMoreBtn = document.querySelector("#provider-link-settings-list .account-more-btn");
      if (anyMoreBtn) {
        anyMoreBtn.click(); await sleep(30);
        assert(!$("#account-menu").hidden,"menu da conta não abriu");
        agentState.projection.routes[1].limits[0].remaining = 61.0;
        listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(80);
        assert(!$("#account-menu").hidden,"atualizar Cotas para agentes fechou o menu da conta");
        key(document.activeElement,"Escape");
      }

      // Copy MCP config + Ver guia.
      clipboardFail = false; copiedText = ""; openGuideCalls = [];
      copyBtn.focus(); copyBtn.click(); await sleep(60);
      assert($("#accounts-status").textContent==="Configuração copiada.","confirmação de cópia incorreta: "+$("#accounts-status").textContent);
      assert(JSON.parse(copiedText).mcpServers.quotadesk.command===agentState.cliPath,"configuração MCP copiada incorreta");
      assert(document.activeElement===copyBtn,"copiar perdeu o foco");
      $("#agent-access-guide").click(); await sleep(40);
      assert(openGuideCalls.some(c => c?.topic==="agent-quotas"),"Ver guia não chamou open_guide com agent-quotas");

      // A failed check keeps what was there, except a number that expired, says so and lets the person try again.
      agentState.projection.routes[1].limits[0].expires_at = new Date(Date.now() + 100).toISOString();
      listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(120);
      agentReadError = "sem resposta";
      listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(80);
      assert(!$("#agent-access-error").hidden&&!$("#agent-access-details").hidden&&toggle.textContent==="Ligado","falha ao conferir apagou a seção ou não avisou");
      assert($('[data-agent-route="codex:local"] .agent-route-value').textContent==="5 h sem leitura · semana 95%","falha ao conferir manteve um número vencido");
      agentReadError = null;
      $("#agent-access-retry").focus(); $("#agent-access-retry").click(); await sleep(80);
      assert($("#agent-access-error").hidden&&document.activeElement===toggle,"Tentar de novo não limpou o aviso ou perdeu o foco");

      // Single-flight coalescing: multiple background readings while one is in flight cause only one follow-up call.
      let releaseCoalesce; holdAgentRead = new Promise(r => { releaseCoalesce = r; });
      const callsBeforeCoalesce = agentAccessCalls;
      listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(20);
      listeners["quotadesk:background-reading"]({payload:["claude"]});
      listeners["quotadesk:background-reading"]({payload:["openrouter"]});
      await sleep(20);
      assert(agentAccessCalls===callsBeforeCoalesce+1,"fez chamadas paralelas de agent_access");
      holdAgentRead = null; releaseCoalesce(); await sleep(80);
      assert(agentAccessCalls===callsBeforeCoalesce+2,"não consolidou as leituras pendentes em uma só chamada: "+(agentAccessCalls-callsBeforeCoalesce));

      // Checking or changing an account changes what agents see.
      const account = liveConnections.find((item) => item.enabled).id;
      for (const act of [
        () => rowOf(account).querySelector(".account-primary-btn").click(),
        () => menuOf(account, "Desativar conta"),
        () => menuOf(account, "Ativar conta"),
      ]) {
        const callsBefore = agentAccessCalls;
        act(); await sleep(120);
        assert(agentAccessCalls>callsBefore,"mudar ou verificar uma conta não atualizou Cotas para agentes");
      }

      // Late agent_access response never overwrites a newer state.
      let releaseLate; holdAgentRead = new Promise(r => { releaseLate = r; });
      listeners["quotadesk:background-reading"]({payload:["codex"]}); await sleep(20);
      holdAgentRead = null;
      toggle.click(); await sleep(100);
      assert(toggle.getAttribute("aria-pressed")==="false"&&$("#agent-access-details").hidden,"desligar não atualizou a seção");
      releaseLate(); await sleep(80);
      assert(toggle.getAttribute("aria-pressed")==="false"&&$("#agent-access-details").hidden,"resposta atrasada religou a seção");
    }

    // WebView2 reports a window that started hidden as visible: the app's answer decides.
    {
      const resting = () => $("#refresh-providers").classList.contains("is-paused");
      const check = async () => { listeners["quotadesk:panel-check"]({}); await sleep(30); };
      panelOpen = false; await check();
      drawn = 0; await sleep(500);
      assert(resting()&&drawn===0,"a página continuou desenhando com o painel escondido: "+drawn);
      panelOpen = true; await check(); await sleep(500);
      assert(!resting()&&drawn>0,"a página não voltou a desenhar com o painel aberto");
      // The panel opens while an older answer is still on its way.
      listeners["quotadesk:panel-hidden"]({});
      let release; holdAlive = new Promise(done=>{ release = done; }); panelOpen = false;
      listeners["quotadesk:panel-check"]({}); await sleep(20);
      listeners["quotadesk:panel-shown"]({}); release(); holdAlive = null; await sleep(30);
      assert(!resting(),"uma resposta antiga escondeu o painel que acabou de abrir");
      panelOpen = null;
    }

    // The app reloads a page that stopped answering, with a form open.
    $("#settings-open").click(); await sleep(50);
    $("#add-connection-quick").click(); await sleep(50);
    choose("#connection-provider","claude"); choose("#connection-option","api");
    for (const [field, value] of [["#connection-name","Conta B"],["#connection-secret","chave-de-b"],["#connection-workspace","workspace-de-b"]]) {
      $(field).value = value; $(field).dispatchEvent(new Event("input",{bubbles:true}));
    }
    assert(!issues.length,"erro na página");
    sessionStorage.setItem("smoke.reloaded","1");
    location.reload();
  } catch(e) {
    document.body.dataset.smokeResult="FAIL "+e.message+" "+issues.join(" | ");
  }
});
`;
const html = (await readFile(path.join(root,"index.html"),"utf8")).replace('<script type="module" src="loft.js">','<script src="/smoke.js"></script><script type="module" src="loft.js">');
const types = {".js":"text/javascript; charset=utf-8",".json":"application/json",".css":"text/css",".png":"image/png",".svg":"image/svg+xml",".woff2":"font/woff2"};
const server = createServer(async(req,res)=>{
  const file=new URL(req.url,"http://localhost").pathname;
  if(file==="/"){res.setHeader("Content-Type","text/html; charset=utf-8");return res.end(html);}
  if(file==="/smoke.js"){res.setHeader("Content-Type","text/javascript; charset=utf-8");return res.end(smoke);}
  const dest=path.resolve(root,"."+file);
  if(!dest.startsWith(root+path.sep)){res.statusCode=404;return res.end();}
  try{res.setHeader("Content-Type",types[path.extname(dest)]||"application/octet-stream");res.end(await readFile(dest));}
  catch{res.statusCode=404;res.end();}
});
await new Promise(r=>server.listen(0,"127.0.0.1",r));
try {
  const edge=process.env.QDESK_EDGE_PATH || path.join(process.env["ProgramFiles(x86)"] || "C:/Program Files (x86)", "Microsoft/Edge/Application/msedge.exe");
  const stdout=await new Promise((resolve,reject)=>{
    let out="";
    const child=spawn(edge,["--headless=new","--disable-gpu","--disable-background-networking","--disable-extensions","--no-first-run","--no-default-browser-check","--user-data-dir="+profile,"--virtual-time-budget=45000","--dump-dom","http://127.0.0.1:"+server.address().port+"/"],{windowsHide:true});
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", data => { out += data; });
    child.stderr.resume();
    const timeout = setTimeout(() => {
      child.kill();
      reject(Error("Edge não terminou o teste em 45 segundos"));
    }, 45_000);
    child.on("error", error => { clearTimeout(timeout); reject(error); });
    child.on("close", () => { clearTimeout(timeout); resolve(out); });
  });
  const result=stdout.match(/data-smoke-result="([^"]*)"/)?.[1]||"FAIL sem resultado";
  console.log(result);
  if(result!=="PASS") process.exitCode=1;
} finally {
  server.close();
  const resolvedProfile = await realpath(profile);
  if (path.dirname(resolvedProfile) === tempRoot && path.basename(resolvedProfile).startsWith("qd-edge-smoke-")) {
    try { await rm(resolvedProfile, {recursive:true, force:true, maxRetries:2}); }
    catch { console.warn("O Edge deixou o perfil temporário em uso."); }
  }
}

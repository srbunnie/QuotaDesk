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
const codexConnection = {id:"fixture-codex",providerId:"codex",optionId:"subscription",displayName:"Codex",billingMode:"subscription",enabled:true};
const pausedConnection = {id:"fixture-magnific",providerId:"magnific",optionId:"credits",displayName:"Magnific",billingMode:"credits",enabled:true,hasSecret:true};
const fixtureQuota = {checked_at:1797780000,windows:[{label:"Semanal",used_percent:20}]};
window.__TAURI__ = {
  core: { invoke: async (name) => {
    if (name==="hide_panel") panelHideCalls++;
    if (name==="ui_demo_mode") return false;
    if (name==="window_preferences") return {visible_providers:["codex","claude","antigravity"]};
    if (name==="provider_statuses") return {providers:[]};
    if (name==="claude_pending_sessions") return [];
    if (name==="codex_quota") {
      if (readingFails) throw Error("consulta simulada indisponível");
      return fixtureQuota;
    }
    if (name==="claude_quota") return {windows:[]};
    if (name==="antigravity_quota") return {activity_state:"idle",quota:{windows:[]}};
    if (name==="provider_connections") return [codexConnection, pausedConnection];
    if (name==="connection_catalog") return [{id:"codex",label:"Codex",options:[{id:"subscription",label:"Assinatura local"}]}];
    if (name==="check_app_update") return {available:false,latest_version:"0.5.1"};
    if (name==="usage_history") return sample;
    if (name==="app_build_info") return {version:"0.5.1",target:"Windows x64",channel:"beta",commit:"9a864c2",build_epoch:1797780000};
    if (name==="list_monitors") return [];
    return {};
  }},
  event:{ listen: async ()=>()=>{} },
  window:{ getCurrentWindow:()=>({}) },
};
const sleep = t=>new Promise(r=>setTimeout(r,t));
const assert = (value,name)=>{ if (!value) throw Error(name); };
const key = (element,key)=>element.dispatchEvent(new KeyboardEvent("keydown",{key,bubbles:true,cancelable:true}));
window.addEventListener("load", async ()=>{
  const $=s=>document.querySelector(s);
  try {
    for(let i=0;i<60&&!$("#settings-dialog").open&&!issues.length;i++){
      $("#settings-open").click(); if(!$("#settings-dialog").open) await sleep(50);
    }
    assert($("#settings-dialog").open,"configurações não abriram");
    assert(!$("#settings-page-geral").hidden,"Geral oculto");
    assert($("#settings-page-tela-usb").hidden,"Tela USB vazou em Geral");
    const lastGood = $("#last-valid-refresh").textContent;
    const lastAttempt = $("#last-refresh").textContent;
    assert(lastGood!=="—"&&lastAttempt!=="—","leituras sem horário");
    $("#settings-tab-conexoes").click(); await sleep(100);
    assert($("#connection-reading-codex").textContent.includes("Leitura válida"),"leitura inicial sem estado");
    const pausedRow = $('[data-connection-id="fixture-magnific"]');
    assert(pausedRow?.querySelector(".connection-status-pill")?.textContent==="Pausada","Magnific continua ativa na lista");
    const pausedToggle = pausedRow.querySelector('input[type="checkbox"]');
    assert(pausedToggle.disabled&&!pausedToggle.checked,"conexão pausada pode ser reativada");
    const pausedActions = [...pausedRow.querySelectorAll(".connection-actions button")];
    assert(pausedActions.length===1&&pausedActions[0].textContent==="Remover","ações de integração pausada incorretas");
    readingFails = true;
    await sleep(1100);
    $("#refresh-providers").click(); await sleep(100);
    assert($("#last-refresh").textContent!==lastAttempt,"ciclo de consulta não avançou");
    assert($("#last-valid-refresh").textContent===lastGood,"falha substituiu a última leitura válida");
    assert($("#connection-reading-codex").textContent.includes("desatualizada"),"falha não sinalizada na aba Conexões");
    $("#settings-tab-cartoes").click();
    key($("#settings-tab-cartoes"),"ArrowRight");
    assert(document.activeElement===$("#settings-tab-tela-usb"),"seta não focou Tela USB");
    assert(!$("#settings-page-tela-usb").hidden&&$("#settings-page-cartoes").hidden,"abas inconsistentes");
    $("#settings-tab-sobre").click(); await sleep(100);
    assert($("#build-source").textContent.includes("beta")&&$("#build-source").textContent.includes("9a864c2"),"identificação da build");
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
    document.body.dataset.smokeResult="PASS";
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
    const child=spawn(edge,["--headless=new","--disable-gpu","--disable-background-networking","--disable-extensions","--no-first-run","--no-default-browser-check","--user-data-dir="+profile,"--virtual-time-budget=10000","--dump-dom","http://127.0.0.1:"+server.address().port+"/"],{windowsHide:true});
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

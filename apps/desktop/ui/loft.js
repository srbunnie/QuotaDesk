import { createLoftAnimation } from "./loft-animation.js";
import { windowDurationSeconds } from "./dock-model.js";
import { dropsFor, hash, isLively, lightning, mix, rgb, skyState } from "./sky-model.js";
import { buildMonitorModel, buildQuotaRows, formatTemperature, isSettingsPageVisible, parseCoordinates, transitionPanelState } from "./monitor-model.js";

const $ = (selector) => document.querySelector(selector);
const uiDemoMode = await window.__TAURI__.core.invoke("ui_demo_mode").catch(() => false);
if (uiDemoMode) $("#demo-label").hidden = false;
let traySettingsRequested = false, settingsHandlerReady = false;
let panelVisible = true, providerUiReady = false, refreshRequestedWhileLoading = false;
let notifyPending = true, notifyRenewals = true, soundOnAttention = false;
let attentionAudioContext = null;
let refreshIntervalSeconds = 15, providerPollTimers = [];
let loftAnimationReady = false, loftAnimation = null;
let sceneMode = "loft", backgroundMode = "dynamic", animatePersonas = true, animateMonitors = true;
let weatherEnabled = false, weatherCity = null, weatherSnapshot = null, weatherTimer = null, monitorFrame = 0, weatherUnit = "c";
let weatherGeneration = 0, weatherBusy = false;
// The weather clock: only while the panel is visible and it is raining, drizzling, snowing or storming.
let weatherTick = 0, weatherAnimation = null;
let pendingSessions = [];
// Per-tool card choices from the "⋯" menu (saved in the profile): detail level and hidden quota windows.
let cardDensity = {}, hiddenWindows = {};
const dismissedPendingKeys = new Set();
void window.__TAURI__.event.listen("quotadesk:open-settings", () => {
  if (settingsHandlerReady) void openSettings();
  else traySettingsRequested = true;
}).catch(() => {});
void window.__TAURI__.event.listen("quotadesk:panel-hidden", () => {
  panelVisible = false;
  stopLoftAnimation();
  ensureWeatherAnimation();
}).catch(() => {});
void window.__TAURI__.event.listen("quotadesk:panel-shown", () => {
  panelVisible = true;
  startLoftAnimation();
  if (providerUiReady) refreshAllProviders();
  else refreshRequestedWhileLoading = true;
}).catch(() => {});
window.addEventListener("focus", startLoftAnimation);
window.addEventListener("blur", stopLoftAnimation);
const canvas = $("#loft"), ctx = canvas.getContext("2d", { alpha: false });
const turingCanvas = $("#turing-frame"), turingCtx = turingCanvas.getContext("2d");
const landscapeCanvas = document.createElement("canvas");
landscapeCanvas.width = 480; landscapeCanvas.height = 320;
const landscapeCtx = landscapeCanvas.getContext("2d");
const order = ["codex", "claude", "magnific", "antigravity", "figma", "openrouter"];
let providerOrder = [...order], visibleProviders = [...order];
const labels = { codex: "ChatGPT Codex", claude: "Claude Code", antigravity: "Antigravity", magnific: "Magnific", figma: "Figma Agent", openrouter: "OpenRouter" };
const manifest = await fetch("assets/office/manifest.json").then((r) => r.json());
const plate = await loadImage("assets/office/voxel-loft.png"), sprites = new Map();
const RETRO_POSES = ["type-a", "type-b", "blink", "look", "wait", "coffee", "sip", "sleep", "stretch", "nosig-a", "nosig-b", "chair"];
for (const id of order) for (const pose of RETRO_POSES) { try { sprites.set(`${id}:${pose}`, await loadImage(`assets/providers/${id}/poses/${pose}.png`)); } catch {} }
// The "Retrô" look (WinForms ClassicOffice): optional, the Loft still draws when the plate is missing.
const retroPlate = await loadImage("assets/office/voxel-office.png").catch(() => null);
let page = 0, frame = 0, turingPage = 0, turingFrame = 0, turingEnabled = false, turingFrameInFlight = false, turingRetryAfter = 0, lastTuringFrameKey = null;
loftAnimation = createLoftAnimation({
  isReady: () => loftAnimationReady,
  isVisible: () => panelVisible,
  hasFocus: () => document.hasFocus(),
  onFrame: () => { if (animatePersonas) frame++; if (animateMonitors) monitorFrame++; render(); },
  schedule: (callback, intervalMs) => window.setInterval(callback, intervalMs),
  cancel: (timer) => window.clearInterval(timer),
});
let positionLocked = false, turingLandscape = false;
let showHeader = true, uiScale = 1, borderGlow = "normal", textFont = "roboto", titleFont = "exo2";
const TEXT_FONTS = { roboto: '"Roboto", "Segoe UI", sans-serif', jetbrains: '"JetBrains Mono", Consolas, monospace', system: '"Segoe UI", system-ui, sans-serif' };
const TITLE_FONTS = { exo2: '"Exo 2", sans-serif', roboto: '"Roboto", "Segoe UI", sans-serif', jetbrains: '"JetBrains Mono", Consolas, monospace' };
let providerStates = new Map();
let categoryMembers = {};
let antigravityGroup = null, antigravityGroups = [], lastAntigravitySnapshot = null, lastManualGroupStep = 0;
let lastPersistedAntigravityGroup, preferencesLoaded = false;
function loadImage(src) { return new Promise((resolve, reject) => { const image = new Image(); image.onload = () => resolve(image); image.onerror = reject; image.src = src; }); }
function updatePanelClock() {
  const now = new Date();
  const weekday = new Intl.DateTimeFormat("pt-BR", { weekday: "short" }).format(now).replace(".", "").toUpperCase();
  const date = new Intl.DateTimeFormat("pt-BR", { day: "2-digit", month: "2-digit" }).format(now);
  $("#panel-date").textContent = weekday + ", " + date;
  $("#panel-time").textContent = new Intl.DateTimeFormat("pt-BR", { hour: "2-digit", minute: "2-digit", hour12: false }).format(now);
}
updatePanelClock();
setInterval(updatePanelClock, 15000);
// ClassicOffice.cs, in plate pixels: the two windows (sky behind the glass) and the three desks in card order.
const RETRO = {
  width: 1494, height: 381,
  windows: [[389, 27, 238, 188], [1010, 26, 216, 189]],
  stations: [
    { screen: [256, 171, 93, 71], anchor: [74, 366] },
    { screen: [799, 172, 111, 71], anchor: [610, 366] },
    { screen: [1259, 173, 121, 70], anchor: [1094, 368] },
  ],
};
// Where each persona's chair wheel sits inside its pose canvas (ProviderModuleCatalog anchorX).
const RETRO_ANCHOR_X = { codex: 42, claude: 46, antigravity: 32, magnific: 27, figma: 65, openrouter: 24 };
const LOFT_CANVAS_HEIGHT = canvas.height;

/** ClassicOffice.PoseFor: one pose per real state, with small variations so nobody sits frozen. */
function retroPose(state, slot) {
  if (!animatePersonas) return { working: "type-a", waiting: "wait", idle: "coffee" }[state] ?? "nosig-a";
  const t = frame + slot * 23;
  if (state === "working") return t % 170 < 10 ? "look" : t % 37 < 2 ? "blink" : Math.floor(t / 3) % 2 === 0 ? "type-a" : "type-b";
  if (state === "waiting") return "wait";
  if (state === "idle") return (frame + slot * 13) % 45 < 7 ? "sip" : "coffee";
  return Math.floor(t / 14) % 2 === 0 ? "nosig-a" : "nosig-b";
}

function renderRetro(selected) {
  if (canvas.width !== RETRO.width) canvas.width = RETRO.width;
  if (canvas.height !== RETRO.height) canvas.height = RETRO.height;
  ctx.fillStyle = "#080a12"; ctx.fillRect(0, 0, RETRO.width, RETRO.height);
  for (const [x, y, w, h] of RETRO.windows) {
    ctx.save(); ctx.translate(x, y); ctx.beginPath(); ctx.rect(0, 0, w, h); ctx.clip();
    drawSceneSky(ctx, w, h, weatherTick);
    ctx.restore();
  }
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(retroPlate, 0, 0, RETRO.width, RETRO.height);
  selected.forEach((id, slot) => {
    const station = RETRO.stations[slot];
    const state = providerStates.get(id) ?? "unknown";
    const [sx, sy, sw, sh] = station.screen;
    paintMonitorScreen(ctx, sx, sy, sw, sh, id, state, monitorFrame + slot * 5, providerFreshness.get(id) ?? "live");
    const sprite = sprites.get(`${id}:${retroPose(state, slot)}`) || sprites.get(`${id}:type-a`);
    if (sprite) ctx.drawImage(sprite, station.anchor[0] - (RETRO_ANCHOR_X[id] ?? 32), station.anchor[1] - sprite.height);
  });
  flashScene(ctx, RETRO.width, RETRO.height);
}

function render() {
 const model = buildMonitorModel(order.map((id) => ({
   id,
   label: labels[id],
   ...(id === "magnific" ? { category: "criativos", categoryLabel: "Criativos" } : {}),
 })), {
   provider_order: providerOrder,
   visible_providers: visibleProviders,
   category_members: categoryMembers,
   page: page + 1,
 }, 3);
 page = model.page - 1;
 const visibleOrder = model.visibleProviders.map((provider) => provider.selectedMember.id);
 const pageCount = model.pageCount;
 const selected = model.selected.map((provider) => provider.selectedMember.id);
 $("#providers").dataset.count = String(selected.length);
 for (const [id, item] of providerCards) item.card.hidden = !selected.includes(id);
 model.selected.forEach((slot) => {
   const member = slot.selectedMember;
   const item = providerCards.get(member.id);
   if (!item) return;
   item.card.hidden = false;
   item.card.dataset.provider = member.id;
   item.card.dataset.density = cardDensity[member.id] ?? "full";
   item.card.dataset.category = slot.category ?? "";
   item.card.style.setProperty("--provider-accent", providerAccent[member.id] ?? providerAccent.fallback);
   item.icon.src = `assets/logos/${member.id}.png`;
   item.icon.alt = "";
   item.name.textContent = slot.category ? slot.label : member.label;
   item.pill.textContent = slot.category ? member.label.toUpperCase() : statusPill(providerStates.get(member.id));
   item.card.title = item.detail.title;
   item.cycle.hidden = !slot.category || slot.members.length < 2;
   if (!item.cycle.hidden) item.cycleLabel.textContent = `${slot.members.findIndex((entry) => entry.id === member.id) + 1}/${slot.members.length}`;
 });
 const retro = Boolean(sceneMode === "retro" && retroPlate && selected.length === 3);
 if (document.body.classList.contains("is-retro") !== retro) {
   document.body.classList.toggle("is-retro", retro);
   // Cards switch between the Loft rows and the retro body with the scene.
   for (const item of providerCards.values()) if (item.lastQuota) renderQuota(item, item.lastQuota);
 }
 if (retro) renderRetro(selected);
 const roomWidth = manifest.providers[1].room[1];
 if (!retro && canvas.height !== LOFT_CANVAS_HEIGHT) canvas.height = LOFT_CANVAS_HEIGHT;
 if (!retro && canvas.width !== roomWidth * selected.length) canvas.width = roomWidth * selected.length;
 if (!retro) ctx.clearRect(0, 0, canvas.width, canvas.height);
 if (!retro) drawSceneSky(ctx, canvas.width, canvas.height, weatherTick);
 ctx.imageSmoothingEnabled = false;
 if (!retro) selected.forEach((id, slot) => {
   const room = manifest.providers.find((entry) => entry.id === id);
   if (!room) return;
   const sourceX = room.room[0], destX = slot * roomWidth;
   ctx.drawImage(plate, sourceX * 2, 0, roomWidth * 2, manifest.height * 2, destX, 0, roomWidth, manifest.height);
   const index = order.indexOf(id);
   if (room.screen) paintMonitorScreen(ctx, destX + room.screen[0] - sourceX, room.screen[1], room.screen[2], room.screen[3], id, providerStates.get(id) ?? "unknown", monitorFrame + index * 5);
   const cycle = Math.floor(frame / 7 + index * 5) % 4;
   const state = providerStates.get(id) ?? "unknown";
   const pose = !animatePersonas ? (state === "working" ? "type-a" : state === "idle" ? "coffee" : "look")
     : state === "working" ? (cycle % 2 ? "type-a" : "type-b") : state === "idle" ? (cycle % 2 ? "coffee" : "look") : state === "waiting" ? "look" : (cycle % 2 ? "type-a" : "look");
   const sprite = sprites.get(id + ":" + pose) || sprites.get(id + ":type-a");
   if (sprite) {
     const w = sprite.width * room.spriteScale, h = sprite.height * room.spriteScale;
     const x = destX + room.seat - sourceX;
     ctx.drawImage(sprite, x - w / 2, manifest.floorY - h, w, h);
   }
 });
 if (!retro) flashScene(ctx, canvas.width, canvas.height);
 ensureWeatherAnimation();
 const first = selected.length ? page * 3 + 1 : 0;
 const last = Math.min(visibleOrder.length, page * 3 + selected.length);
 $("#room-range").textContent = "Salas " + first + "–" + last + " de " + visibleOrder.length;
 $("#previous").disabled = page === 0;
 $("#next").disabled = page >= pageCount - 1;
}
/** Current sky from the clock, the saved place's sun times and the live weather (WinForms SkyService.Compute). */
function currentSky() {
  const now = new Date(), minutes = now.getHours() * 60 + now.getMinutes();
  const toMinutes = (value) => { const match = value?.match(/T(\d{2}):(\d{2})/); return match ? Number(match[1]) * 60 + Number(match[2]) : null; };
  const live = weatherEnabled || uiDemoMode ? weatherSnapshot : null;
  return skyState({
    minutes,
    sunrise: toMinutes(live?.sunrise) ?? 360,
    sunset: toMinutes(live?.sunset) ?? 1080,
    code: live ? live.weather_code : null,
    cloudCover: live ? live.cloud_cover : null,
    alwaysNight: backgroundMode === "night",
  });
}

const CLOUD_SHAPE = ["...####....", ".########..", "###########", ".#########."];

/**
 * The sky behind the windows, after WinForms SharedOfficeScene.PaintSky: gradient, stars, sun or moon, voxel
 * clouds by real cloud cover, and the live weather (drizzle, rain, storm with lightning, snow, fog).
 * `tick` drives the motion; the weather clock advances it several times a second while it rains or snows.
 */
function drawSceneSky(target, width, height, tick) {
  const sky = currentSky();
  // Canvas pixels per on-screen pixel: the retro plate is drawn at 1494 px and shown at about 850, so
  // streaks and flakes are sized for the screen, not the canvas, or they vanish when scaled down.
  const k = Math.max(1, target.canvas.width / (target.canvas.clientWidth || target.canvas.width));
  const gradient = target.createLinearGradient(0, 0, 0, height);
  gradient.addColorStop(0, rgb(sky.top)); gradient.addColorStop(1, rgb(sky.bottom));
  target.fillStyle = gradient; target.fillRect(0, 0, width, height);
  const clear = 1 - Math.min(1, Math.max(0, sky.cloud / 100));
  if (sky.night > .35) {
    const alpha = Math.min(1, (sky.night - .35) / .5) * (.2 + .8 * clear);
    for (let i = 0; i < Math.max(12, width / 7); i++) {
      const twinkle = (i + Math.floor(tick / 9)) % 5 === 0 ? .35 : 1;
      target.fillStyle = `rgba(235,240,255,${(alpha * twinkle).toFixed(3)})`;
      const size = (i % 4 === 0 ? 2 : 1) * k;
      target.fillRect(hash(i * 7 + 3) % width, hash(i * 13 + 1) % Math.max(1, Math.floor(height * .6)), size, size);
    }
  }
  if (sky.night > .5) {
    // Square voxel moon, as in WinForms; dimmed behind clouds.
    const alpha = Math.min(1, (sky.night - .3) / .4) * (.35 + .65 * clear), size = Math.max(6, height * .07);
    target.fillStyle = `rgba(254,252,214,${alpha.toFixed(3)})`; target.fillRect(width * .78, height * .16, size, size);
  } else if (sky.sunT > -.03 && sky.sunT < 1.03) {
    const t = Math.min(.999, Math.max(0, sky.sunT)), size = Math.max(7, height * .08);
    const cx = width * (.08 + t * .84), cy = height * .62 - Math.sin(Math.PI * t) * height * .45;
    const strength = sky.cloud > 85 ? .35 : 1, warm = t < .08 || t > .92;
    target.fillStyle = warm ? `rgba(255,170,90,${strength})` : `rgba(255,236,150,${strength})`;
    target.fillRect(cx - size / 2, cy - size / 2, size, size);
  }
  // Voxel clouds: count and colour follow the real cover; wet weather turns them grey.
  const wet = ["drizzle", "rain", "storm"].includes(sky.kind);
  const base = wet || sky.kind === "cloudy" ? mix([150, 156, 170], [40, 44, 58], sky.night) : mix([242, 245, 252], [62, 68, 92], sky.night);
  const cloudColor = mix(base, sky.bottom, .18);
  const count = sky.kind === "clear" && sky.cloud < 8 ? 0 : sky.cloud < 15 ? 3 : sky.cloud < 40 ? 7 : sky.cloud < 70 ? 11 : 16;
  if (sky.cloud >= 80) for (let band = 0; band < 3; band++) { target.fillStyle = rgb(cloudColor, (200 - band * 55) / 255); target.fillRect(0, band * 4, width, 4); }
  const cell = Math.max(2, height / 75), span = width + 80;
  target.fillStyle = rgb(cloudColor, .92);
  for (let i = 0; i < Math.ceil(count * width / 900); i++) {
    const x = ((hash(i * 29 + 3) % span) + tick * (.18 + (i % 4) * .05) * (span / 900)) % span - 40;
    const y = 3 + hash(i * 7 + 3) % Math.max(1, Math.floor(height * .3));
    CLOUD_SHAPE.forEach((row, r) => [...row].forEach((dot, c) => { if (dot === "#") target.fillRect(x + c * cell, y + r * cell, cell, cell); }));
  }
  // Falling weather, in screen-space streaks so it reads at any canvas size.
  const drops = Math.round(dropsFor(sky.kind) * Math.max(1, width / k / 110));
  if (drops) {
    target.strokeStyle = `rgba(190,212,245,${sky.kind === "drizzle" ? .5 : .72})`;
    target.lineWidth = 1.2 * k;
    const fall = 7 * k;
    for (let i = 0; i < drops; i++) {
      const y = (hash(i * 7) % height + tick * fall) % height;
      const x = ((hash(i * 13 + 5) % width) - y / 3 + width) % width;
      target.beginPath(); target.moveTo(x, y); target.lineTo(x - fall * .27, y + fall); target.stroke();
    }
  }
  if (sky.kind === "snow") {
    target.fillStyle = "rgba(245,248,255,.9)";
    for (let i = 0; i < Math.round(16 * Math.max(1, width / k / 110)); i++) {
      const y = (hash(i * 5) % height + tick * k) % height;
      const x = ((hash(i * 11) % width) + Math.sin((tick + i * 9) / 6) * 3 * k + width) % width;
      target.fillRect(x, y, 2 * k, 2 * k);
    }
  }
  if (sky.kind === "fog") { target.fillStyle = rgb(mix([190, 196, 206], [60, 64, 80], sky.night), .43); target.fillRect(0, 0, width, height); }
  if (sky.kind === "storm" && lightning(tick)) {
    target.fillStyle = "rgba(235,240,255,.5)"; target.fillRect(0, 0, width, height);
    let bx = 10 + hash(tick) % Math.max(1, width - 20);
    target.fillStyle = "#fff";
    for (let step = 0; step < 10; step++) { bx += (hash(tick + step) % 3 - 1) * 2.5 * k; target.fillRect(bx, step * height / 14, 2 * k, height / 14); }
  }
}

function ensureWeatherAnimation() {
  const wanted = panelVisible && sceneMode !== "cards" && isLively(currentSky().kind);
  if (wanted && weatherAnimation === null) weatherAnimation = setInterval(() => { weatherTick++; render(); }, 110);
  else if (!wanted && weatherAnimation !== null) { clearInterval(weatherAnimation); weatherAnimation = null; }
}

/** A storm's lightning lights the whole room for a moment, not just the glass. */
function flashScene(target, width, height) {
  if (currentSky().kind === "storm" && lightning(weatherTick)) {
    target.fillStyle = "rgba(220,228,255,.11)"; target.fillRect(0, 0, width, height);
  }
}
function paintMonitorScreen(target, x, y, width, height, id, state, tick, freshness = "live") {
  target.save(); target.beginPath(); target.rect(x,y,width,height); target.clip();
  target.fillStyle = "#080b12"; target.fillRect(x,y,width,height);
  const u = Math.max(1,width/38), v = Math.max(1,height/13), accent = providerAccent[id] || "#73b7ff";
  const pixel = (color,px,py,w,h) => { target.fillStyle=color; target.fillRect(x+px*u,y+py*v,Math.max(1,w*u),Math.max(1,h*v)); };
  if (freshness === "stale" || freshness === "offline") {
    const tone = freshness === "stale" ? "rgba(255,189,96,.55)" : "rgba(148,163,184,.38)";
    for (let i = 0; i < 18; i++) {
      target.fillStyle = tone;
      target.fillRect(x + ((i * 19 + 5) % 38) * u, y + ((i * 7 + 2) % 13) * v, u, v);
    }
    pixel(freshness === "stale" ? "#ffbd60" : "#64748b", 17, 4, 4, 1);
    pixel(freshness === "stale" ? "#ffbd60" : "#64748b", 18, 6, 2, 2);
    pixel(freshness === "stale" ? "#ffbd60" : "#64748b", 18, 9, 2, 1);
    target.restore();
    return;
  }
  if (state === "working") {
    pixel("#202637",0,0,38,2); pixel(accent,2,1,7,1);
    for(let row=0;row<Math.max(3,Math.floor(height/(v*2.3)));row++){const hash=((row+Math.floor(tick/3))*31+order.indexOf(id)*67)>>>0;pixel("#56627a",1,3+row*2,1,1);pixel(row%3===0?accent:row%3===1?"#77c9ef":"#d7dff0",4+hash%4,3+row*2,7+hash%11,1);}
  } else if(state === "waiting") { pixel("#66748d",3,3,22,1);pixel("#414c63",3,5,17,1);pixel("#414c63",3,7,12,1);pixel(accent,3,10,Math.floor(tick/4)%2?3:1,2);
  } else if(state === "unknown") { for(let i=0;i<28;i++){target.fillStyle="rgba(160,180,220,"+(.18+(i%5)*.08)+")";target.fillRect(x+((i*17+Math.floor(tick/2)*11)%38)*u,y+((i*7+tick)%13)*v,u,v);}
  } else if(id === "claude") { const cx=19,cy=6,r=3+Math.floor((Math.sin(tick/4)+1)*2);for(let a=0;a<8;a++){const angle=a*Math.PI/4+tick/26;for(let k=1;k<r+3;k++)pixel(accent,Math.round(cx+Math.cos(angle)*k),Math.round(cy+Math.sin(angle)*k),1,1);}
  } else if(id === "antigravity") { const colors=["#4285f4","#ea4335","#fbbc05","#34a853"],c=colors[Math.floor(tick/6)%4];for(let r=0;r<6;r++){pixel(c,18-Math.floor(r/2),6-r,1+Math.floor(r/2)*2,1);pixel(c,18-Math.floor(r/2),6+r,1+Math.floor(r/2)*2,1);}
  } else if(id === "figma") { const colors=["#f24e1e","#a259ff","#1abcfe"];for(let i=0;i<3;i++){pixel("#272b36",2+i*12,2,10,9);pixel(colors[i],3+i*12,3,8,2);pixel("#9aa7bd",3+i*12,6,6,1);}
  } else if(id === "openrouter") { const nodes=[[4,3],[34,3],[4,10],[34,10]],cx=19,cy=6;target.strokeStyle=accent;target.globalAlpha=.65;for(const n of nodes){target.beginPath();target.moveTo(x+cx*u,y+cy*v);target.lineTo(x+n[0]*u,y+n[1]*v);target.stroke();pixel("#e6e8f0",n[0],n[1],1,1);}const n=nodes[Math.floor(tick/12)%4],t=tick%12/12;pixel("#fff",Math.round(cx+(n[0]-cx)*t),Math.round(cy+(n[1]-cy)*t),1,1);pixel(accent,cx,cy,2,2);
  } else { const bx=tick%Math.max(1,Math.floor(width/u-8)),by=Math.round((Math.sin(tick/5)+1)*3);pixel(accent,bx,by,6,4);pixel("rgba(90,160,255,.35)",Math.max(0,bx-2),Math.max(0,by-1),6,4); }
  target.restore();
}
const providerAccent = { codex: "#249eff", claude: "#ff6b16", magnific: "#d345f5", antigravity: "#8772ff", figma: "#55b9ff", openrouter: "#55b9ff", fallback: "#55b9ff" };
function statusPill(state) {
  return ({ working: "TRABALHANDO", waiting: "AGUARDANDO", idle: "OCIOSO", unknown: "SEM SINAL" })[state] ?? "SEM SINAL";
}
function cycleCategory(category, step) {
  const model = buildMonitorModel(order.map((id) => ({ id, label: labels[id], ...(id === "magnific" ? { category: "criativos", categoryLabel: "Criativos" } : {}) })), {
    provider_order: providerOrder, visible_providers: visibleProviders, category_members: categoryMembers, page: page + 1,
  }, 3);
  const next = model.cycleCategoryMember(`category:${category}`, step);
  if (!next) return;
  categoryMembers = { ...categoryMembers, [category]: next.id };
  render();
  if (next.id === "codex") void refreshProviderQuota(next.id, "codex_quota");
  else if (next.id === "claude") void refreshProviderQuota(next.id, "claude_quota");
  else if (next.id === "magnific" || next.id === "openrouter") void refreshMcpQuota(next.id);
  else if (next.id === "figma") void refreshFigmaHealth();
}
function startLoftAnimation() {
  if (sceneMode !== "cards" && (animatePersonas || animateMonitors)) loftAnimation?.start();
  else loftAnimation?.stop();
}

function stopLoftAnimation() {
  loftAnimation?.stop();
}

const providerFreshness = new Map();
let nextPollDeadline = 0;

function formatFreshnessTimestamp(epoch) {
  if (!epoch) return "sem leitura";
  return new Date(epoch * 1000).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

function resolveQuotaFreshness(quota) {
  if (!quota) return "offline";
  if (quota.stale) return "stale";
  if ((quota.windows ?? []).length && !quota.error) return "live";
  return "offline";
}

function applyCardFreshness(card, quota) {
  const providerId = card.card.dataset.provider;
  const freshness = resolveQuotaFreshness(quota);
  card.card.dataset.freshness = freshness;
  if (providerId) providerFreshness.set(providerId, freshness);
  const lines = [];
  if (card.card.dataset.sourceLabel) lines.push(`Fonte: ${card.card.dataset.sourceLabel}`);
  lines.push(`Última leitura válida: ${formatFreshnessTimestamp(quota?.checked_at)}`);
  if (quota?.last_attempt_at) lines.push(`Última tentativa: ${formatFreshnessTimestamp(quota.last_attempt_at)}`);
  if (quota?.source_updated_at && quota.source_updated_at !== quota.checked_at) {
    lines.push(`Atualizado na origem: ${formatFreshnessTimestamp(quota.source_updated_at)}`);
  }
  card.card.title = lines.join("\n");
}

function updateRefreshRing() {
  const button = $("#refresh-providers");
  if (!button) return;
  button.classList.toggle("is-paused", !panelVisible);
  if (!panelVisible || !nextPollDeadline || uiDemoMode) {
    button.style.setProperty("--refresh-offset", "100");
    return;
  }
  const totalMs = Math.max(1000, refreshIntervalSeconds * 1000);
  const remainingMs = Math.max(0, nextPollDeadline - Date.now());
  const progress = 1 - Math.min(1, remainingMs / totalMs);
  button.style.setProperty("--refresh-offset", String((100 - progress * 100).toFixed(1)));
}

setInterval(updateRefreshRing, 500);

function scheduleProviderPolling(seconds) {
  for (const timer of providerPollTimers) clearInterval(timer);
  refreshIntervalSeconds = seconds;
  if (uiDemoMode) { providerPollTimers = []; nextPollDeadline = 0; updateRefreshRing(); return; }
  const interval = seconds * 1000;
  nextPollDeadline = Date.now() + interval;
  updateRefreshRing();
  providerPollTimers = [
    setInterval(() => {
      nextPollDeadline = Date.now() + interval;
      updateRefreshRing();
      if (panelVisible || turingEnabled) { void refreshStatuses(); void refreshPendingSessions(); markProvidersRefreshed(); }
    }, interval),
    setInterval(() => {
      if (!panelVisible) return;
      if (visibleProviders.includes("codex")) void refreshProviderQuota("codex", "codex_quota");
      if (visibleProviders.includes("claude")) void refreshProviderQuota("claude", "claude_quota");
    }, interval),
    setInterval(() => {
      if ((panelVisible && visibleProviders.includes("antigravity")) || turingEnabled) void refreshAntigravity();
    }, interval),
    setInterval(() => {
      if (!panelVisible) return;
      if (visibleProviders.includes("magnific")) void refreshMcpQuota("magnific");
      if (visibleProviders.includes("openrouter")) void refreshMcpQuota("openrouter");
    }, Math.max(60000, interval)),
  ];
}
$("#previous").addEventListener("click",()=>{page=Math.max(0,page-1);render();}); $("#next").addEventListener("click",()=>{page++;render();});
const providerCards = new Map();
for (const id of order) {
  const card = document.createElement("div");
  card.className = "provider";
  card.dataset.provider = id;
  card.dataset.state = "unknown";
  const head = document.createElement("div"); head.className = "provider-head";
  const icon = document.createElement("img"); icon.className = "provider-icon"; icon.src = `assets/logos/${id}.png`; icon.alt = "";
  const identity = document.createElement("div"); identity.className = "provider-identity";
  const name = document.createElement("strong");
  name.textContent = labels[id];
  const detail = document.createElement("small");
  detail.textContent = "Consultando estado local…";
  const pillRow = document.createElement("div"); pillRow.className = "provider-pill-row";
  const pill = document.createElement("span"); pill.className = "provider-pill"; pill.textContent = "SEM SINAL";
  const cycle = document.createElement("div"); cycle.className = "category-cycle"; cycle.hidden = true;
  const cyclePrevious = document.createElement("button"); cyclePrevious.type = "button"; cyclePrevious.innerHTML = '<img src="icons/lucide/chevron-left.svg" alt="">'; cyclePrevious.setAttribute("aria-label", "Provider criativo anterior");
  const cycleLabel = document.createElement("span"); cycleLabel.className = "category-cycle-label";
  const cycleNext = document.createElement("button"); cycleNext.type = "button"; cycleNext.innerHTML = '<img src="icons/lucide/chevron-right.svg" alt="">'; cycleNext.setAttribute("aria-label", "Próximo provider criativo");
  cyclePrevious.addEventListener("click", () => cycleCategory("criativos", -1));
  cycleNext.addEventListener("click", () => cycleCategory("criativos", 1));
  cycle.append(cyclePrevious, cycleLabel, cycleNext);
  pillRow.append(pill, cycle);
  identity.append(name, pillRow);
  const menu = document.createElement("button"); menu.type = "button"; menu.className = "provider-menu"; menu.innerHTML = '<img src="icons/lucide/ellipsis.svg" alt="">';
  menu.setAttribute("aria-label", `Opções de ${labels[id]}`);
  menu.setAttribute("aria-haspopup", "menu"); menu.setAttribute("aria-expanded", "false");
  menu.addEventListener("click", (event) => { event.stopPropagation(); openCardMenu(providerCards.get(id)?.card.dataset.provider || id, menu); });
  head.append(icon, identity, menu);
  const divider = document.createElement("div"); divider.className = "provider-divider";
  const limits = document.createElement("div");
  limits.className = "provider-limits";
  limits.hidden = true;
  const groupPicker = document.createElement("div");
  groupPicker.className = "provider-group-picker";
  groupPicker.hidden = true;
  const previousGroup = document.createElement("button");
  previousGroup.type = "button"; previousGroup.innerHTML = '<img src="icons/lucide/chevron-left.svg" alt="">'; previousGroup.setAttribute("aria-label", "Grupo de modelos anterior");
  const groupLabel = document.createElement("small"); groupLabel.className = "provider-group-label";
  const nextGroup = document.createElement("button");
  nextGroup.type = "button"; nextGroup.innerHTML = '<img src="icons/lucide/chevron-right.svg" alt="">'; nextGroup.setAttribute("aria-label", "Próximo grupo de modelos");
  previousGroup.addEventListener("click", () => stepAntigravityGroup(-1));
  nextGroup.addEventListener("click", () => stepAntigravityGroup(1));
  groupPicker.append(previousGroup, groupLabel, nextGroup);
  card.append(head, divider, limits, detail, groupPicker);
  $("#providers").append(card);
  providerCards.set(id, { card, detail, icon, name, pill, cycle, cycleLabel, menu, limits, groupPicker, groupLabel });
}
const stateLabels = { working: "Trabalhando", waiting: "Aguardando", idle: "Ocioso", unknown: "Sem sinal" };
async function refreshStatuses(force = false) {
  if (uiDemoMode) return;
  try {
    const snapshot = await window.__TAURI__.core.invoke("provider_statuses", { force });
    providerStates = new Map(snapshot.providers.map((provider) => [provider.id, provider.state]));
    for (const provider of snapshot.providers) {
      const card = providerCards.get(provider.id);
      if (!card) continue;
      card.card.dataset.state = provider.state;
      card.detail.textContent = `${stateLabels[provider.state] ?? "Sem sinal"} · ${provider.detail}`;
      card.detail.title = `${provider.source}${provider.updated_at ? ` · atualizado em ${new Date(Number(provider.updated_at) * 1000).toLocaleTimeString()}` : ""}`;
    }
    render();
  } catch {
    for (const { card, detail } of providerCards.values()) {
      if (card.dataset.state === "unknown") detail.textContent = "Estado local indisponível";
    }
  }
}

function pendingSessionKey(session) {
  return `${session.project}\u0000${session.kind}\u0000${session.since_ms}`;
}

function pendingAge(sinceMs) {
  const seconds = Math.max(0, Math.floor((Date.now() - sinceMs) / 1000));
  if (seconds < 60) return "agora";
  if (seconds < 3600) return `há ${Math.floor(seconds / 60)} min`;
  return `há ${Math.floor(seconds / 3600)} h`;
}

function renderPendingSessions() {
  const list = $("#pending-list"), button = $("#pending-open"), dismissAll = $("#dismiss-all-pending");
  const currentKeys = new Set(pendingSessions.map(pendingSessionKey));
  for (const key of dismissedPendingKeys) if (!currentKeys.has(key)) dismissedPendingKeys.delete(key);
  const visible = pendingSessions.filter((session) => !dismissedPendingKeys.has(pendingSessionKey(session)));
  const count = $("#pending-count");
  count.textContent = String(visible.length);
  count.hidden = visible.length === 0;
  button.title = visible.length ? `${visible.length} sessÃ£o(Ãµes) aguardando vocÃª` : "Avisos pendentes";
  button.classList.toggle("has-pending", visible.length > 0);
  button.setAttribute("aria-label", `${visible.length} sessão(ões) aguardando você`);
  dismissAll.disabled = visible.length === 0;
  list.replaceChildren();
  if (!visible.length) {
    const empty = document.createElement("p");
    empty.className = "pending-empty";
    empty.textContent = pendingSessions.length ? "Todos os avisos foram dispensados." : "Nenhuma sessão aguardando você.";
    list.append(empty);
    return;
  }
  for (const session of visible) {
    const entry = document.createElement("div"); entry.className = "pending-entry";
    const main = document.createElement("div"); main.className = "pending-entry-main";
    const title = document.createElement("strong"); title.textContent = `Claude Code · ${session.project}`;
    const detail = document.createElement("small"); detail.textContent = `${session.kind} · ${pendingAge(session.since_ms)}`;
    const dismiss = document.createElement("button"); dismiss.type = "button"; dismiss.textContent = "Dispensar";
    dismiss.addEventListener("click", () => { dismissedPendingKeys.add(pendingSessionKey(session)); renderPendingSessions(); });
    main.append(title, detail); entry.append(main, dismiss); list.append(entry);
  }
}

async function refreshPendingSessions() {
  if (uiDemoMode) return;
  try {
    pendingSessions = await window.__TAURI__.core.invoke("claude_pending_sessions");
    renderPendingSessions();
  } catch { /* Keep the last in-memory view if the local listener is unavailable. */ }
}

$("#pending-open").addEventListener("click", () => {
  renderPendingSessions();
  $("#pending-dialog").showModal();
});
void window.__TAURI__.event.listen("quotadesk:attention-sound", () => { void playAttentionSound(); }).catch(() => {});

async function enableAttentionSound() {
  const AudioContextClass = window.AudioContext || window.webkitAudioContext;
  if (!AudioContextClass) return false;
  try {
    attentionAudioContext ??= new AudioContextClass();
    await attentionAudioContext.resume();
    return attentionAudioContext.state === "running";
  } catch { return false; }
}

async function playAttentionSound() {
  const context = attentionAudioContext;
  if (!context || context.state === "closed") return;
  try {
    await context.resume();
    const oscillator = context.createOscillator(), gain = context.createGain();
    oscillator.type = "sine";
    oscillator.frequency.value = 660;
    gain.gain.setValueAtTime(0.0001, context.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.12, context.currentTime + 0.02);
    gain.gain.exponentialRampToValueAtTime(0.0001, context.currentTime + 0.18);
    oscillator.connect(gain).connect(context.destination);
    oscillator.start();
    oscillator.stop(context.currentTime + 0.19);
  } catch {}
}
$("#close-pending").addEventListener("click", () => $("#pending-dialog").close());
$("#dismiss-all-pending").addEventListener("click", () => {
  for (const session of pendingSessions) dismissedPendingKeys.add(pendingSessionKey(session));
  renderPendingSessions();
});

async function refreshProviderQuota(id, command, force = false) {
  if (uiDemoMode) return;
  const card = providerCards.get(id);
  if (!card) return;
  try {
    const quota = await window.__TAURI__.core.invoke(command, { force });
    renderQuota(card, quota);
  } catch {
    card.limits.hidden = false;
    card.limits.textContent = "Limites locais indisponíveis";
  }
}

async function refreshFigmaHealth() {
  if (uiDemoMode) return;
  const card = providerCards.get("figma");
  if (!card) return;
  try {
    const health = await window.__TAURI__.core.invoke("refresh_figma_health");
    card.detail.textContent = `${health.label} · ${health.detail}`;
    card.card.dataset.state = health.service_state === "operational" ? "idle" : "unknown";
    card.card.title = `Status público do Figma · ${health.checked_at ? new Date(health.checked_at * 1000).toLocaleString() : "sem consulta"}`;
    card.limits.hidden = false;
    card.limits.textContent = health.quota_notice;
  } catch {
    card.detail.textContent = "Status público do Figma indisponível";
    card.limits.hidden = false;
    card.limits.textContent = "Créditos individuais não disponíveis pela API pública";
  }
}

function prioritizeQuotaWindows(windows) {
  const rank = (label) => {
    if (/5\s*h|5 horas|session/i.test(label ?? "")) return 0;
    if (/seman|week/i.test(label ?? "")) return 1;
    if (/mensal|month/i.test(label ?? "")) return 2;
    return 3;
  };
  return [...windows].sort((a, b) => rank(a.label) - rank(b.label)).slice(0, 3);
}


// ---------------------------------------------------------------- card "⋯" menu (WinForms ShowCardMenu)

const cardMenu = $("#card-menu");
const TIME_WINDOW_TOOLS = new Set(["codex", "claude", "antigravity", "kimi", "opencode"]);
const DENSITIES = [["icon", "Só ícone"], ["state", "Ícone + estado"], ["full", "Dados completos"]];

function quotaWindowKind(label) {
  if (/5\s*h|5 horas|session|sess[aã]o/i.test(label ?? "")) return "five_hour";
  if (/seman|week/i.test(label ?? "")) return "weekly";
  return "other";
}

function closeCardMenu() {
  cardMenu.hidden = true;
  cardMenu.replaceChildren();
  document.querySelectorAll(".provider-menu[aria-expanded='true']").forEach((button) => button.setAttribute("aria-expanded", "false"));
}

function refreshOneProvider(id) {
  if (id === "codex") return refreshProviderQuota("codex", "codex_quota", true);
  if (id === "claude") return refreshProviderQuota("claude", "claude_quota", true);
  if (id === "antigravity") return refreshAntigravity(true);
  if (id === "figma") return refreshFigmaHealth();
  if (id === "magnific" || id === "openrouter") return refreshMcpQuota(id);
  return Promise.resolve();
}

async function saveCardPreferences(id, density, hidden) {
  try {
    const prefs = await window.__TAURI__.core.invoke("set_card_preferences", { provider: id, density, hiddenWindows: hidden });
    cardDensity = prefs.card_density ?? {}; hiddenWindows = prefs.hidden_windows ?? {};
    render();
    const card = providerCards.get(id);
    if (card?.lastQuota) renderQuota(card, card.lastQuota);
  } catch (error) { $("#settings-status").textContent = String(error); }
}

function menuItem(label, action, { checked = null, disabled = false, hint = "" } = {}) {
  const item = document.createElement("button");
  item.type = "button";
  item.setAttribute("role", checked === null ? "menuitem" : "menuitemcheckbox");
  if (checked !== null) item.setAttribute("aria-checked", String(checked));
  item.className = `card-menu-item${checked ? " is-checked" : ""}`;
  item.textContent = label;
  item.disabled = disabled;
  if (hint) item.title = hint;
  item.addEventListener("click", () => { closeCardMenu(); void action(); });
  return item;
}

function menuGroup(title) {
  const heading = document.createElement("div"); heading.className = "card-menu-group"; heading.textContent = title;
  return heading;
}

function openCardMenu(id, button) {
  if (!cardMenu.hidden && cardMenu.dataset.provider === id) { closeCardMenu(); return; }
  closeCardMenu();
  const card = providerCards.get(id);
  const quota = card?.lastQuota;
  const hasReading = Boolean(quota?.windows?.length) && !quota?.error;
  const items = [menuItem("Atualizar consumo", () => refreshOneProvider(id))];
  if (id === "claude") items.push(menuItem("Como ter a cota exata…", () => window.__TAURI__.core.invoke("open_guide", { topic: "connect-claude" }),
    { hint: "O app Claude só registra a cota a cada ~15 min e enquanto está aberto; o Claude Code no terminal informa a cota exata." }));
  if (id === "magnific" || id === "openrouter") items.push(menuItem(hasReading ? "Trocar conta…" : `Conectar ${labels[id]}…`, () => $("#manage-connections").click()));
  if (!hasReading) items.push(menuItem(`Como conectar: ${labels[id]}…`, () => window.__TAURI__.core.invoke("open_guide", { topic: `connect-${id}` })));
  if (id === "claude") {
    const count = pendingSessions.length;
    items.push(menuItem(count ? `Ver pendências (${count})` : "Nenhuma pendência", () => $("#pending-open").click(), { disabled: !count }));
  }
  if (id === "antigravity" && antigravityGroups.length > 1) items.push(menuItem("Próximo grupo / modelo", () => stepAntigravityGroup(1)));
  if (card?.card.dataset.category === "criativos") items.push(menuItem("Próxima ferramenta de Criativos", () => cycleCategory("criativos", 1)));

  const density = cardDensity[id] ?? "full";
  const hidden = hiddenWindows[id] ?? [];
  items.push(menuGroup("Nível visual"));
  for (const [value, label] of DENSITIES) items.push(menuItem(label, () => saveCardPreferences(id, value, hidden), { checked: density === value }));
  if (TIME_WINDOW_TOOLS.has(id)) {
    items.push(menuGroup("Janelas visíveis"));
    for (const [kind, label] of [["five_hour", "5 horas"], ["weekly", "Semanal"]]) {
      const shown = !hidden.includes(kind);
      // The last visible window stays: a card with no rows would read as "no data".
      const lastOne = shown && ["five_hour", "weekly"].filter((other) => !hidden.includes(other)).length <= 1;
      items.push(menuItem(label, () => saveCardPreferences(id, density, shown ? [...hidden, kind] : hidden.filter((other) => other !== kind)),
        { checked: shown, disabled: lastOne }));
    }
  }
  if (visibleProviders.length > 1) items.push(menuItem("Ocultar esta ferramenta", () => saveProviderPreferences(providerOrder, visibleProviders.filter((other) => other !== id))));
  cardMenu.replaceChildren(...items);
  cardMenu.dataset.provider = id;
  cardMenu.hidden = false;
  button.setAttribute("aria-expanded", "true");
  // Below the button, kept inside the window.
  const anchor = button.getBoundingClientRect(), box = cardMenu.getBoundingClientRect();
  const left = Math.min(Math.max(8, anchor.right - box.width), window.innerWidth - box.width - 8);
  const top = anchor.bottom + 6 + box.height > window.innerHeight - 8 ? Math.max(8, anchor.top - box.height - 6) : anchor.bottom + 6;
  Object.assign(cardMenu.style, { left: `${left}px`, top: `${top}px` });
  cardMenu.querySelector("button:not(:disabled)")?.focus();
}

document.addEventListener("pointerdown", (event) => {
  if (!cardMenu.hidden && !cardMenu.contains(event.target) && !event.target.closest(".provider-menu")) closeCardMenu();
});
document.addEventListener("keydown", (event) => { if (event.key === "Escape" && !cardMenu.hidden) { event.stopPropagation(); closeCardMenu(); } }, true);

// ---------------------------------------------------------------- "Retrô" cards (WinForms PaintClassicBody)

// The window each retro card shows when it has both; picked automatically until the user clicks the dots.
const classicView = {};
const PACE_COLOR = (delta) => delta > 10 ? "rgb(255,72,110)" : delta > 3 ? "rgb(255,190,70)" : "rgb(60,255,170)";
const PACE_LABEL = (delta) => delta > 3 ? `ACIMA +${Math.round(delta)}` : delta < -3 ? `FOLGA ${Math.round(-delta)}` : "NO RITMO";

/** Share of the window already elapsed (0–100), or null when the window's length or reset is unknown. */
function pacePercent(window) {
  const duration = windowDurationSeconds(window?.label), reset = window?.resets_at;
  if (!duration || !Number.isFinite(reset)) return null;
  const elapsed = (1 - (reset - Date.now() / 1000) / duration) * 100;
  return elapsed >= 2 && elapsed <= 100 ? elapsed : null;
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function paceFlag(window, stale) {
  const pace = stale ? null : pacePercent(window);
  if (pace === null) return null;
  const used = Number(window.used_percent) || 0;
  const flag = element("i", "classic-flag");
  flag.style.left = `${Math.min(99, Math.max(1, pace)).toFixed(1)}%`;
  flag.style.background = PACE_COLOR(used - pace);
  return { flag, delta: used - pace };
}

function renderClassicBody(card, quota, windows) {
  const id = card.card.dataset.provider;
  const accent = providerAccent[id] ?? providerAccent.fallback;
  const stale = Boolean(quota?.stale);
  const five = windows.find((window) => quotaWindowKind(window.label) === "five_hour");
  const week = windows.find((window) => quotaWindowKind(window.label) === "weekly");
  const both = Boolean(five && week);
  const left = (window) => 100 - (Number(window?.used_percent) || 0);
  const kind = both ? (classicView[id] ?? (left(week) < left(five) ? "weekly" : "five_hour")) : five ? "five_hour" : week ? "weekly" : "other";
  const main = kind === "weekly" ? week : kind === "five_hour" ? five : windows[0];
  const balance = main?.amount != null;
  const body = element("div", "classic-body");

  const top = element("div", "classic-top");
  top.append(element("span", "classic-label", kind === "weekly" ? "USO SEMANAL" : kind === "five_hour" ? "USO 5 HORAS" : balance ? "SALDO" : "USO POR MODELO"));
  if (both) {
    // Two dots: this card can switch between the 5-hour and weekly windows.
    const dots = element("button", "classic-dots");
    dots.type = "button";
    dots.setAttribute("aria-label", `Alternar entre 5 horas e semanal (agora: ${kind === "weekly" ? "semanal" : "5 horas"})`);
    for (const option of ["five_hour", "weekly"]) {
      const dot = element("i", option === kind ? "is-active" : "");
      if (option === kind) dot.style.background = accent;
      dots.append(dot);
    }
    dots.addEventListener("click", (event) => {
      event.stopPropagation();
      classicView[id] = kind === "weekly" ? "five_hour" : "weekly";
      renderQuota(card, quota);
    });
    top.append(dots);
  }
  body.append(top);

  const used = Math.round(Math.max(0, Math.min(100, Number(main?.used_percent) || 0)));
  const expired = Number.isFinite(main?.resets_at) && main.resets_at <= Date.now() / 1000;
  const figure = element("div", "classic-figure");
  const number = element("strong", "classic-number", main && !expired ? `${used}%` : "--");
  number.style.color = !main || expired ? "#46506a" : stale ? "rgb(152,160,196)" : used >= 90 ? "rgb(255,72,110)" : "#f6f8fc";
  const side = element("span", "classic-side");
  if (main && !expired) side.append(element("b", "", main.amount ?? `${100 - used}%`), element("small", "", main.amount ? "disponível" : "restante"));
  else side.append(element("small", "", quota?.error ? "sem dados" : expired ? "aguardando" : "não informado"));
  figure.append(number, side);
  body.append(figure);

  const bar = element("div", "classic-bar");
  if (main && !expired && used > 0) {
    const fill = element("span");
    fill.style.width = `${Math.max(6, used)}%`;
    fill.style.setProperty("--fill", stale ? "rgb(104,110,150)" : used >= 90 ? "rgb(255,72,110)" : accent);
    bar.append(fill);
  }
  const mainPace = main && !expired ? paceFlag(main, stale) : null;
  if (mainPace) bar.append(mainPace.flag);
  body.append(bar);

  const status = element("div", "classic-status");
  const read = quota?.checked_at ? new Date(quota.checked_at * 1000).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" }) : null;
  const freshness = element("span", stale ? "is-stale" : "", read ? `${stale ? "DESATUALIZADO" : "LEITURA"} ${read}` : "AGUARDANDO DADOS");
  if (id === "antigravity" && main) freshness.textContent = (main.group ?? main.label ?? "").slice(0, 35);
  status.append(freshness);
  if (mainPace) { const pace = element("b", "", PACE_LABEL(mainPace.delta)); pace.style.color = PACE_COLOR(mainPace.delta); status.append(pace); }
  body.append(status);

  // The other window as a thin bar, so both stay visible at once.
  const other = both ? (kind === "weekly" ? five : week) : null;
  if (other) {
    const row = element("div", "classic-other");
    const thin = element("div", "classic-thin");
    const fill = element("span");
    const otherUsed = Math.round(Number(other.used_percent) || 0);
    fill.style.width = `${otherUsed}%`;
    fill.style.background = stale ? "rgb(104,110,150)" : otherUsed >= 90 ? "rgb(255,72,110)" : `color-mix(in srgb, ${accent} 70%, white)`;
    thin.append(fill);
    const otherPace = paceFlag(other, stale);
    if (otherPace) thin.append(otherPace.flag);
    const label = element("b", "", `${kind === "weekly" ? "5H" : "SEM"} ${otherUsed}%${otherPace && Math.abs(otherPace.delta) > 3 ? ` ${otherPace.delta > 0 ? "+" : "-"}${Math.round(Math.abs(otherPace.delta))}` : ""}`);
    if (otherPace) label.style.color = PACE_COLOR(otherPace.delta);
    row.append(thin, label);
    body.append(row);
  }

  const box = element("div", "classic-reset");
  const clock = element("i", "classic-clock"); clock.style.borderColor = accent; clock.style.setProperty("--hand", accent);
  const copy = element("div", "classic-reset-copy");
  copy.append(element("small", "", "RENOVA EM"));
  const when = Number.isFinite(main?.resets_at) && !expired ? new Date(main.resets_at * 1000) : null;
  copy.append(element("strong", "", quota?.error && !main ? "sem dados" : when ? formatResetDuration(main.resets_at) : expired ? "renovando" : "--"));
  const date = element("div", "classic-reset-date");
  if (when) {
    date.append(element("span", "", when.toLocaleDateString("pt-BR", { weekday: "short", day: "2-digit", month: "2-digit" }).replace(".", "").replace(/^\w/, (c) => c.toUpperCase())),
      element("span", "", when.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })));
  }
  box.append(clock, copy, date);
  body.append(box);
  card.limits.append(body);
}

function renderQuota(card, quota) {
  card.limits.replaceChildren();
  card.lastQuota = quota;
  // Windows the user switched off in the card menu, unless that would leave the card empty.
  const hiddenKinds = hiddenWindows[card.card.dataset.provider] ?? [];
  let ownWindows = quota?.windows ?? [];
  const kept = ownWindows.filter((window) => !hiddenKinds.includes(quotaWindowKind(window.label)));
  if (kept.length) ownWindows = kept;
  const sortedWindows = ownWindows.length ? prioritizeQuotaWindows(ownWindows) : quota?.windows;
  if (document.body.classList.contains("is-retro") && ownWindows.length) {
    // The retro look brings back the original card: one big window per card instead of stacked rows.
    card.limits.hidden = false;
    renderClassicBody(card, quota, ownWindows);
    applyCardFreshness(card, quota);
    return;
  }
  const normalizedQuota = quota ? { ...quota, windows: sortedWindows } : quota;
  const presentedRows = buildQuotaRows(normalizedQuota, card.card.dataset.provider);
  if (sortedWindows?.length) {
    card.limits.hidden = false;
    for (const [index, source] of sortedWindows.entries()) {
      const window = presentedRows[index];
      const used = window.usedPercent;
      const row = document.createElement("div"); row.className = `quota-row${window.status === "stale" ? " is-stale" : ""}${window.status === "expired" ? " is-expired" : ""}${window.status === "partial" ? " is-partial" : ""}`;
      const heading = createQuotaHeading(source.label || "Uso", used === null ? "--" : used.toFixed(0)+"%");
      const track = document.createElement("div"); track.className = "quota-track";
      if (used !== null) { track.setAttribute("role", "meter"); track.setAttribute("aria-valuenow", String(used)); track.setAttribute("aria-valuemin", "0"); track.setAttribute("aria-valuemax", "100"); }
      else track.setAttribute("aria-hidden", "true");
      const fill = document.createElement("span"); fill.style.width = used === null ? "0%" : used+"%"; track.append(fill);
      // Even-pace marker (WinForms): where usage would be if spent evenly across the window.
      const duration = windowDurationSeconds(source.label);
      if (duration && window.resetAt && window.status === "available") {
        const elapsed = 1 - (window.resetAt - Date.now() / 1000) / duration;
        if (elapsed > 0 && elapsed < 1) {
          const mark = document.createElement("i"); mark.className = "pace-mark"; mark.style.left = `${(elapsed * 100).toFixed(1)}%`;
          mark.title = `Ritmo uniforme: ${Math.round(elapsed * 100)}% da janela já passou`;
          track.append(mark);
        }
      }
      const footer = document.createElement("div"); footer.className = "quota-footer";
      const baseRemaining = window.amount ?? (window.remainingPercent === null ? window.resetHint : `${window.remainingPercent.toFixed(0)}% restante`);
      const baseReset = window.resetAt ? (window.status === "expired" ? "renovação pendente" : `renova em ${formatResetDuration(window.resetAt)}`) : "";
      const remaining = document.createElement("span"); remaining.textContent = baseRemaining;
      const reset = document.createElement("span"); reset.textContent = baseReset;
      footer.append(remaining, reset); row.append(heading, track, footer); card.limits.append(row);
      if (window.status !== "missing" && window.detailText) {
        row.setAttribute("role", "button"); row.tabIndex = 0;
        row.setAttribute("aria-label", `${window.label}: alternar detalhe de renovação e ritmo`);
        const toggleDetail = () => {
          const showing = row.dataset.detailOpen !== "true";
          row.dataset.detailOpen = String(showing);
          row.classList.toggle("is-detail-open", showing);
          remaining.textContent = showing ? window.detailText : baseRemaining;
          reset.textContent = showing ? "" : baseReset;
        };
        row.addEventListener("click", toggleDetail);
        row.addEventListener("keydown", (event) => {
          if (event.key === "Enter" || event.key === " ") { event.preventDefault(); toggleDetail(); }
        });
      }
    }
    if (["magnific", "openrouter"].includes(card.card.dataset.provider)) appendCreditPacePlaceholder(card.limits, quota.demo_pace);
    if (quota.stale) { const stale = document.createElement("small"); stale.className = "quota-stale"; stale.textContent = "Leitura desatualizada"; card.limits.append(stale); }
  } else if (quota.error) {
    card.limits.hidden = false;
    for (const window of presentedRows) {
      const row = document.createElement("div"); row.className = "quota-row is-unknown";
      const heading = createQuotaHeading(window.label, "--");
      const track = document.createElement("div"); track.className = "quota-track"; track.setAttribute("aria-hidden", "true");
      const fill = document.createElement("span"); fill.style.width = "0%"; track.append(fill);
      const footer = document.createElement("div"); footer.className = "quota-footer";
      const remaining = document.createElement("span"); remaining.textContent = "Sem leitura local disponível";
      const reset = document.createElement("span"); reset.textContent = "";
      footer.append(remaining, reset); row.append(heading, track, footer); card.limits.append(row);
    }
    if (["magnific", "openrouter"].includes(card.card.dataset.provider)) appendCreditPacePlaceholder(card.limits);
  } else {
    card.limits.hidden = false;
    const id = card.card.dataset.provider;
    const windows = ["codex", "claude", "kimi", "opencode"].includes(id)
      ? ["5 HORAS", "SEMANAL"]
      : [id === "magnific" || id === "openrouter" ? "CRÉDITOS" : "LIMITES"];
    for (const label of windows) {
      const row = document.createElement("div"); row.className = "quota-row is-unknown";
      const heading = createQuotaHeading(label, "--");
      const track = document.createElement("div"); track.className = "quota-track"; track.setAttribute("aria-hidden", "true");
      const fill = document.createElement("span"); fill.style.width = "0%"; track.append(fill);
      const footer = document.createElement("div"); footer.className = "quota-footer";
      const remaining = document.createElement("span"); remaining.textContent = "Conecte uma conta para consultar";
      const reset = document.createElement("span"); reset.textContent = "";
      footer.append(remaining, reset); row.append(heading, track, footer); card.limits.append(row);
    }
    if (["magnific", "openrouter"].includes(id)) appendCreditPacePlaceholder(card.limits);
  }
  applyCardFreshness(card, quota);
}
function createQuotaHeading(label, value) {
  const heading = document.createElement("div"); heading.className = "quota-heading";
  const title = document.createElement("strong"); title.textContent = label;
  const used = document.createElement("span"); used.className = "quota-used";
  const caption = document.createElement("small"); caption.textContent = "usado";
  const amount = document.createElement("strong"); amount.textContent = value;
  used.append(caption, amount); heading.append(title, used);
  return heading;
}
function formatResetDuration(resetAt) {
  const minutes = Math.max(0, Math.round((resetAt * 1000 - Date.now()) / 60000));
  const days = Math.floor(minutes / 1440), hours = Math.floor((minutes % 1440) / 60), remainder = minutes % 60;
  if (days) return `${days}d ${hours}h`;
  if (hours) return `${hours}h ${remainder}min`;
  return `${remainder}min`;
}
function appendCreditPacePlaceholder(container, pace = null) {
  const row = document.createElement("div"); row.className = `quota-row quota-pace${pace ? "" : " is-unknown"}`;
  row.append(createQuotaHeading("RITMO", pace?.value ?? "--/dia"));
  const track = document.createElement("div"); track.className = "quota-track"; track.setAttribute("aria-hidden", "true");
  const fill = document.createElement("span"); fill.style.width = `${pace?.percent ?? 0}%`; track.append(fill);
  const footer = document.createElement("div"); footer.className = "quota-footer"; footer.textContent = pace?.detail ?? "Histórico de ritmo indisponível";
  row.append(track, footer); container.append(row);
}
function applyDemoData() {
  const now = Math.floor(Date.now() / 1000);
  weatherSnapshot = { city: "São Paulo, SP", weather_code: 3, cloud_cover: 78, temperature_c: 22, sunrise: "2026-11-26T05:12", sunset: "2026-11-26T18:18", observed_at: "simulado" };
  const hours = (value) => value * 3600, days = (value) => value * 86400;
  const quota = (rows, extra = {}) => ({
    windows: rows.map(([label, used, reset, amount]) => ({ label, used_percent: used, resets_at: reset ? now + reset : null, ...(amount ? { amount } : {}) })),
    ...extra,
  });
  const data = {
    codex: quota([["5 HORAS", 7, hours(3) + 24 * 60], ["SEMANAL", 16, days(6) + hours(11)]]),
    claude: quota([["5 HORAS", 2, hours(4) + 38 * 60], ["SEMANAL", 87, days(3) + hours(22)]]),
    magnific: quota([["CRÉDITOS", 48, 0, "23.400 disponíveis de 45.000"]], {
      demo_pace: { value: "~1.665/dia", percent: 50, detail: "acaba em ~13d 16h (10/12)" },
    }),
    antigravity: quota([["GEMINI · SEMANAL", 30, days(6) + hours(23)]]),
    figma: quota([["SERVIÇO", 0, 0, "Operacional (simulado)"]]),
    openrouter: quota([["CRÉDITOS", 42, days(23), "Saldo de demonstração"]]),
  };
  providerStates = new Map([["codex", "idle"], ["claude", "idle"], ["magnific", "idle"], ["antigravity", "working"], ["figma", "idle"], ["openrouter", "idle"]]);
  render();
  for (const [id, item] of providerCards) {
    item.detail.textContent = "Dados demonstrativos · sem consulta ao provider";
    item.detail.title = "Amostra sintética local";
    item.card.title = "Demonstração: valores fictícios";
    renderQuota(item, data[id]);
  }
}
async function refreshMcpQuota(providerId) {
  if (uiDemoMode) return;
  const card = providerCards.get(providerId);
  if (!card) return;
  try {
    const quota = await window.__TAURI__.core.invoke("mcp_quota", { providerId });
    renderQuota(card, quota);
    if (quota.windows?.length) {
      card.card.dataset.state = "idle";
      card.detail.textContent = quota.stale ? "Saldo desatualizado · mostrando a última leitura" : "Conta conectada · leitura somente de créditos";
    } else if (quota.error) {
      card.card.dataset.state = "unknown";
      card.detail.textContent = quota.error;
    }
  } catch {
    card.card.dataset.state = "unknown";
    card.detail.textContent = "Não foi possível ler os créditos";
  }
}

async function refreshAntigravity(force = false) {
  if (uiDemoMode) return;
  const card = providerCards.get("antigravity");
  if (!card) return;
  try {
    const snapshot = await window.__TAURI__.core.invoke("antigravity_quota", { force });
    applyAntigravitySnapshot(card, snapshot);
  } catch {
    card.card.dataset.state = "unknown";
    card.detail.textContent = "Estado local do Antigravity indisponível";
    card.limits.hidden = false;
    card.limits.textContent = "Limites locais indisponíveis";
  }
}

function groupForWindow(window) {
  if (window.group) return window.group;
  return window.label.includes(" · ") ? window.label.split(" · ", 1)[0] : window.label;
}

function applyAntigravitySnapshot(card, snapshot) {
  providerStates.set("antigravity", snapshot.activity_state);
  card.card.dataset.state = snapshot.activity_state;
  // Antigravity 2.34+ hides its session token; without its discovery file say so instead of a generic "no signal".
  const tokenProtected = snapshot.source_state === "token_protected";
  card.detail.textContent = tokenProtected
    ? "Antigravity aberto · servidor local não encontrado"
    : `${stateLabels[snapshot.activity_state] ?? "Sem sinal"} · ${snapshot.activity_detail}`;
  card.card.title = tokenProtected && snapshot.quota.error ? snapshot.quota.error : "Servidor local do Antigravity em loopback";
  const groups = [...new Set((snapshot.quota.windows ?? []).map(groupForWindow))];
  if (lastAntigravitySnapshot && Date.now() - lastManualGroupStep >= 30 * 60 * 1000) {
    const previous = new Map(lastAntigravitySnapshot.quota.windows.map((window) => [window.label, window.used_percent]));
    const increased = snapshot.quota.windows
      .filter((window) => previous.has(window.label) && window.used_percent > previous.get(window.label) + 0.05)
      .sort((left, right) => right.used_percent - left.used_percent)[0];
    if (increased) antigravityGroup = groupForWindow(increased);
  }
  antigravityGroups = groups;
  if (groups.length && !groups.includes(antigravityGroup)) antigravityGroup = groups[0];
  const selected = groups.includes(antigravityGroup) ? antigravityGroup : null;
  card.groupPicker.hidden = groups.length < 2;
  if (selected) {
    const index = groups.indexOf(selected);
    card.groupLabel.textContent = `${selected} (${index + 1}/${groups.length})`;
    card.groupLabel.title = selected;
    renderQuota(card, {
      ...snapshot.quota,
      windows: snapshot.quota.windows.filter((window) => groupForWindow(window) === selected)
    });
  } else if (!(snapshot.quota.windows ?? []).length) {
    renderQuota(card, snapshot.quota);
    if (tokenProtected) {
      for (const remaining of card.limits.querySelectorAll(".quota-row.is-unknown .quota-footer span:first-child")) remaining.textContent = "Arquivo de descoberta ausente";
    }
    const reconnect = document.createElement("button");
    reconnect.type = "button";
    reconnect.className = "welcome-mini-btn";
    reconnect.textContent = tokenProtected ? "Verificar de novo" : "Reconectar";
    reconnect.addEventListener("click", async () => {
      reconnect.disabled = true;
      reconnect.textContent = tokenProtected ? "Verificando…" : "Reconectando…";
      await refreshAntigravity(true);
    });
    card.limits.append(reconnect);
  } else {
    renderQuota(card, snapshot.quota);
  }
  if (tokenProtected && snapshot.quota.error) {
    const note = document.createElement("small");
    note.className = "quota-stale";
    note.textContent = snapshot.quota.error;
    card.limits.append(note);
  }
  if (preferencesLoaded && antigravityGroup !== lastPersistedAntigravityGroup) {
    lastPersistedAntigravityGroup = antigravityGroup;
    void window.__TAURI__.core.invoke("set_antigravity_group", { group: antigravityGroup }).catch(() => {});
  }
  lastAntigravitySnapshot = snapshot;
}

function stepAntigravityGroup(step) {
  if (antigravityGroups.length < 2) return;
  const index = Math.max(0, antigravityGroups.indexOf(antigravityGroup));
  antigravityGroup = antigravityGroups[(index + step + antigravityGroups.length) % antigravityGroups.length];
  lastManualGroupStep = Date.now();
  const card = providerCards.get("antigravity");
  if (card && lastAntigravitySnapshot) applyAntigravitySnapshot(card, lastAntigravitySnapshot);
}

function visibleTuringProviders() {
  return buildMonitorModel(order.map((id) => ({ id, label: labels[id] })), {
    provider_order: providerOrder,
    visible_providers: visibleProviders,
  }, 3).visibleProviders.map((provider) => provider.selectedMember.id);
}

function turingPagesCount() {
  return Math.max(1, Math.ceil(visibleTuringProviders().length / 3));
}

function turingWeatherKind(snapshot) {
  if (!snapshot) return "sun";
  const code = snapshot.weather_code;
  if (code >= 95) return "storm";
  if ((code >= 51 && code <= 67) || (code >= 80 && code <= 82)) return "rain";
  if (code >= 1 && code <= 48) return "cloud";
  return "sun";
}

function drawTuringWeatherIcon(ctx, kind, x, y, size) {
  ctx.save();
  ctx.translate(x, y);
  const s = size / 16;
  ctx.scale(s, s);
  if (kind === "sun") {
    ctx.fillStyle = "#ffbe3b";
    ctx.beginPath();
    ctx.arc(8, 8, 3.6, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#ffbe3b";
    ctx.lineWidth = 1.4;
    for (let i = 0; i < 8; i++) {
      const a = (i * Math.PI) / 4;
      ctx.beginPath();
      ctx.moveTo(8 + Math.cos(a) * 5.2, 8 + Math.sin(a) * 5.2);
      ctx.lineTo(8 + Math.cos(a) * 7.2, 8 + Math.sin(a) * 7.2);
      ctx.stroke();
    }
  } else {
    ctx.fillStyle = "#cbd5e1";
    ctx.beginPath();
    ctx.arc(6.2, 7.5, 3.3, 0, Math.PI * 2);
    ctx.arc(10.2, 7.0, 3.8, 0, Math.PI * 2);
    ctx.arc(12.6, 8.3, 2.3, 0, Math.PI * 2);
    ctx.fillRect(4.2, 7.8, 9.6, 3.1);
    ctx.fill();
    if (kind === "rain" || kind === "storm") {
      ctx.strokeStyle = "#55b9ff";
      ctx.lineWidth = 1.4;
      ctx.lineCap = "round";
      for (const rx of kind === "storm" ? [4.5, 11.5] : [5, 8, 11]) {
        ctx.beginPath();
        ctx.moveTo(rx, 12.0);
        ctx.lineTo(rx - 0.9, 14.8);
        ctx.stroke();
      }
    }
    if (kind === "storm") {
      ctx.fillStyle = "#ffd43b";
      ctx.beginPath();
      ctx.moveTo(8.8, 10.6);
      ctx.lineTo(6.6, 13.4);
      ctx.lineTo(8.3, 13.4);
      ctx.lineTo(7.3, 15.8);
      ctx.lineTo(10.4, 12.6);
      ctx.lineTo(8.6, 12.6);
      ctx.closePath();
      ctx.fill();
    }
  }
  ctx.restore();
}

function drawTuringFreshnessLed(ctx, x, y, freshness) {
  ctx.save();
  ctx.fillStyle = "#080a10";
  ctx.fillRect(x, y, 6, 6);
  ctx.fillStyle = freshness === "live" ? "#22c55e" : freshness === "stale" ? "#ffbd60" : "#ef4444";
  ctx.fillRect(x + 1, y + 1, 4, 4);
  ctx.restore();
}

function overallTuringHealth(ids) {
  const states = ids.map((id) => providerFreshness.get(id) ?? "live");
  if (states.some((s) => s === "offline")) return "offline";
  if (states.some((s) => s === "stale")) return "stale";
  return "live";
}

function drawTuringClockWeather(ctx, rightX, topY, overallHealth = "live") {
  const timeText = new Intl.DateTimeFormat("pt-BR", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  }).format(new Date());
  const tempText = formatTemperature(weatherSnapshot?.temperature_c, weatherUnit);
  const kind = turingWeatherKind(weatherSnapshot);

  ctx.save();
  ctx.font = "bold 11px Consolas, monospace";
  const timeW = ctx.measureText(timeText).width;
  const tempW = ctx.measureText(tempText).width;
  const iconSize = 14;
  const pillW = Math.ceil(10 + timeW + 8 + iconSize + 5 + tempW + 14);
  const pillH = 20;
  const pillX = rightX - pillW;
  const pillY = topY;

  ctx.fillStyle = "rgba(8, 10, 16, 0.78)";
  ctx.strokeStyle = "#30394b";
  ctx.lineWidth = 1;
  ctx.fillRect(pillX, pillY, pillW, pillH);
  ctx.strokeRect(pillX + 0.5, pillY + 0.5, pillW - 1, pillH - 1);

  drawTuringFreshnessLed(ctx, pillX + 5, pillY + 7, overallHealth);

  ctx.fillStyle = "#ff8a36";
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  ctx.fillText(timeText, pillX + 14, pillY + pillH / 2 + 0.5);

  const iconX = pillX + 14 + timeW + 6;
  drawTuringWeatherIcon(ctx, kind, iconX, pillY + (pillH - iconSize) / 2, iconSize);

  ctx.fillStyle = "#eaf0fa";
  ctx.fillText(tempText, iconX + iconSize + 4, pillY + pillH / 2 + 0.5);
  ctx.restore();
}

function drawTuringFrame(view) {
  const turingProviders = visibleTuringProviders();
  if (turingLandscape) {
    drawTuringLandscape(view, turingProviders);
    return;
  }
  const rowHeight = 160, scale = 148 / manifest.height, roomWidth = 363 * scale;
  drawSceneSky(turingCtx, 320, 480, monitorFrame);
  turingCtx.imageSmoothingEnabled = false;
  const pageIds = turingProviders.slice(view * 3, view * 3 + 3);
  for (const [row, id] of pageIds.entries()) {
    const room = manifest.providers.find((candidate) => candidate.id === id);
    if (!room) continue;
    const x = (320 - roomWidth) / 2, y = row * rowHeight + 6;
    turingCtx.drawImage(plate, room.room[0] * 2, 0, room.room[1] * 2, manifest.height * 2,
      x, y, roomWidth, 148);
    const state = providerStates.get(id) ?? "unknown";
    const freshness = providerFreshness.get(id) ?? "live";
    if (room.screen) { const [sx, sy, sw, sh] = room.screen; paintMonitorScreen(turingCtx, x + (sx - room.room[0]) * scale, y + sy * scale, sw * scale, sh * scale, id, state, Math.floor(monitorFrame / 6), freshness); }
    const pose = state === "working" ? (Math.floor(turingFrame / 7 + row * 5) % 2 ? "type-a" : "type-b")
      : state === "idle" ? "coffee" : "look";
    const sprite = sprites.get(`${id}:${pose}`) || sprites.get(`${id}:type-a`);
    if (sprite) {
      const width = sprite.width * room.spriteScale * scale, height = sprite.height * room.spriteScale * scale;
      const seatX = x + (room.seat - room.room[0]) * scale;
      turingCtx.drawImage(sprite, seatX - width / 2, y + manifest.floorY * scale - height, width, height);
    }
    drawTuringFreshnessLed(turingCtx, x + 6, y + 6, freshness);
  }
  drawTuringClockWeather(turingCtx, 314, 6, overallTuringHealth(pageIds));
}

function drawTuringLandscape(view, turingProviders) {
  landscapeCtx.fillStyle = "#080a0e";
  landscapeCtx.fillRect(0, 0, 480, 320);
  landscapeCtx.imageSmoothingEnabled = false;
  const pageIds = turingProviders.slice(view * 3, view * 3 + 3);
  for (const [column, id] of pageIds.entries()) {
    const room = manifest.providers.find((candidate) => candidate.id === id);
    if (!room) continue;
    const x = column * 160, scale = 148 / room.room[1], roomHeight = manifest.height * scale;
    landscapeCtx.save(); landscapeCtx.translate(x, 0); drawSceneSky(landscapeCtx, 160, 320, monitorFrame); landscapeCtx.restore();
    landscapeCtx.fillStyle = "#dce5f5";
    landscapeCtx.font = "12px system-ui";
    landscapeCtx.textAlign = "center";
    landscapeCtx.fillText(labels[id], x + 80, 20, 148);
    const artY = 43 + (220 - roomHeight) / 2;
    landscapeCtx.drawImage(plate, room.room[0] * 2, 0, room.room[1] * 2, manifest.height * 2,
      x + 6, artY, 148, roomHeight);
    const state = providerStates.get(id) ?? "unknown";
    const freshness = providerFreshness.get(id) ?? "live";
    if (room.screen) { const [sx, sy, sw, sh] = room.screen; paintMonitorScreen(landscapeCtx, x + 6 + (sx - room.room[0]) * scale, artY + sy * scale, sw * scale, sh * scale, id, state, Math.floor(monitorFrame / 6), freshness); }
    const pose = state === "working" ? (Math.floor(turingFrame / 7 + column * 5) % 2 ? "type-a" : "type-b")
      : state === "idle" ? "coffee" : "look";
    const sprite = sprites.get(`${id}:${pose}`) || sprites.get(`${id}:type-a`);
    if (sprite) {
      const spriteScale = scale * room.spriteScale;
      const width = sprite.width * spriteScale, height = sprite.height * spriteScale;
      const seatX = x + 6 + (room.seat - room.room[0]) * scale;
      const floorY = artY + manifest.floorY * scale;
      landscapeCtx.drawImage(sprite, seatX - width / 2, floorY - height, width, height);
    }
    drawTuringFreshnessLed(landscapeCtx, x + 10, artY + 6, freshness);
    if (column < 2) {
      landscapeCtx.fillStyle = "#30394b";
      landscapeCtx.fillRect(x + 159, 0, 1, 320);
    }
  }
  drawTuringClockWeather(landscapeCtx, 474, 6, overallTuringHealth(pageIds));
  turingCtx.setTransform(1, 0, 0, 1, 0, 0);
  turingCtx.clearRect(0, 0, 320, 480);
  turingCtx.translate(320, 0);
  turingCtx.rotate(Math.PI / 2);
  turingCtx.drawImage(landscapeCanvas, 0, 0);
  turingCtx.setTransform(1, 0, 0, 1, 0, 0);
}

async function pushTuringFrame(view = turingPage) {
  if (!turingEnabled || turingFrameInFlight || Date.now() < turingRetryAfter) return;
  const turingProviders = visibleTuringProviders();
  const ids = turingProviders.slice(view * 3, view * 3 + 3);
  const states = ids.map((id) => providerStates.get(id) ?? "unknown");
  const freshnessStates = ids.map((id) => providerFreshness.get(id) ?? "live");
  const animationStep = animatePersonas || animateMonitors ? Math.floor(turingFrame / 64) : 0;
  const now = new Date();
  const minuteKey = `${now.getHours()}:${now.getMinutes()}`;
  const weatherKey = weatherSnapshot
    ? [weatherSnapshot.weather_code, formatTemperature(weatherSnapshot.temperature_c, weatherUnit)]
    : null;
  const frameKey = JSON.stringify([view, turingLandscape, ids, states, freshnessStates, animationStep, minuteKey, weatherKey]);
  if (frameKey === lastTuringFrameKey) return;
  turingFrameInFlight = true;
  try {
    drawTuringFrame(view);
    const image = turingCanvas.toDataURL("image/png").split(",", 2)[1];
    await window.__TAURI__.core.invoke("turing_send_frame", { framePngBase64: image });
    lastTuringFrameKey = frameKey;
    $("#turing-toggle").title = "Tela Turing conectada · somente escritórios voxel";
  } catch (error) {
    lastTuringFrameKey = null;
    turingRetryAfter = Date.now() + 5000;
    $("#turing-toggle").title = String(error);
  } finally {
    turingFrameInFlight = false;
  }
}

async function refreshTuringStatus() {
  try {
    const status = await window.__TAURI__.core.invoke("turing_screen_status");
    const button = $("#turing-toggle");
    button.textContent = turingEnabled ? "Ligado" : "Desligado";
    button.setAttribute("aria-pressed", String(turingEnabled));
    const statusLabel = $("#turing-status");
    if (statusLabel) statusLabel.textContent = status.connected ? `Conectada em ${status.port_name}`
      : status.port_name ? `Encontrada em ${status.port_name} · desligada`
        : status.supported ? "Nenhuma tela USB encontrada" : "Saída indisponível neste sistema";
    button.title = status.connected ? `Conectada em ${status.port_name} · somente escritórios voxel`
      : status.port_name ? `Tela Turing encontrada em ${status.port_name}`
        : status.supported ? "Tela Turing não encontrada" : "Saída Turing indisponível neste sistema";
  } catch {}
}

$("#turing-rescan").addEventListener("click", async () => {
  const button = $("#turing-rescan"), statusLabel = $("#turing-status");
  button.disabled = true;
  lastTuringFrameKey = null;
  turingRetryAfter = 0;
  statusLabel.textContent = "Procurando a tela USB…";
  try {
    const status = await window.__TAURI__.core.invoke("turing_rescan");
    statusLabel.textContent = status.connected ? `Conectada em ${status.port_name}`
      : status.port_name ? `Encontrada em ${status.port_name} · desligada`
        : status.supported ? "Nenhuma tela USB encontrada" : "Saída indisponível neste sistema";
    if (turingEnabled) {
      await pushTuringFrame();
      await refreshTuringStatus();
    }
  } catch (error) {
    statusLabel.textContent = `Falha ao procurar: ${error}`;
  } finally { button.disabled = false; }
});

$("#turing-toggle").addEventListener("click", async () => {
  try {
    turingEnabled = await window.__TAURI__.core.invoke("set_turing_enabled", { enabled: !turingEnabled });
    if (turingEnabled) { turingRetryAfter = 0; lastTuringFrameKey = null; }
    $("#turing-toggle").setAttribute("aria-pressed", String(turingEnabled));
    await refreshTuringStatus();
    if (turingEnabled) await pushTuringFrame();
  } catch (error) { $("#turing-toggle").title = String(error); }
});

let connectionCatalog = [], connections = [], editingConnection = null;
const verificationResults = new Map();
const connectionDialog = $("#connections-dialog");
const connectionList = $("#connection-list");
const connectionEditor = $("#connection-editor");
const connectionStatus = $("#connections-status");
const connectionProvider = $("#connection-provider");
const connectionOption = $("#connection-option");
function billingLabel(mode) { return ({ subscription: "Assinatura", token_metered: "Por tokens", credits: "Créditos" })[mode] ?? mode; }
async function loadConnections() {
  [connectionCatalog, connections] = await Promise.all([
    window.__TAURI__.core.invoke("connection_catalog"),
    window.__TAURI__.core.invoke("provider_connections")
  ]);
  renderConnections();
}
function renderConnections() {
  connectionList.replaceChildren();
  if (!connections.length) {
    const empty = document.createElement("div");
    empty.className = "connection-empty";
    empty.textContent = "Nenhuma conexão cadastrada neste perfil local.";
    connectionList.append(empty);
    return;
  }
  for (const connection of connections) {
    const provider = connectionCatalog.find((item) => item.id === connection.providerId);
    const option = provider?.options.find((item) => item.id === connection.optionId);
    const row = document.createElement("div"); row.className = "connection-row";
    const enabled = document.createElement("input"); enabled.type = "checkbox"; enabled.checked = connection.enabled;
    enabled.setAttribute("aria-label", `Ativar ${connection.displayName}`);
    enabled.addEventListener("change", async () => {
      try { await window.__TAURI__.core.invoke("set_provider_connection_enabled", { id: connection.id, enabled: enabled.checked }); await loadConnections(); }
      catch (error) { enabled.checked = connection.enabled; connectionStatus.textContent = String(error); }
    });
    const info = document.createElement("div"); info.className = "connection-info";
    const title = document.createElement("strong"); title.textContent = connection.displayName;
    const detail = document.createElement("small");
    const verified = verificationResults.get(connection.id);
    detail.textContent = verified?.message ?? `${provider?.label ?? connection.providerId} · ${option?.label ?? connection.optionId} · ${billingLabel(connection.billingMode)}${connection.accountLabel ? ` · ${connection.accountLabel}` : ""}${connection.hasSecret ? " · credencial protegida" : ""}`;
    info.append(title, detail);
    const actions = document.createElement("div"); actions.className = "connection-actions";
    if (connection.optionId === "subscription" && ["codex", "claude", "antigravity", "cursor", "kimi", "opencode"].includes(connection.providerId)) {
      const verify = document.createElement("button"); verify.type = "button"; verify.textContent = "Verificar";
      verify.addEventListener("click", async () => {
        verify.disabled = true;
        connectionStatus.textContent = `Verificando a fonte local de ${provider?.label ?? connection.providerId}…`;
        try {
          const result = await window.__TAURI__.core.invoke("verify_provider_connection", { id: connection.id });
          verificationResults.set(connection.id, result);
          connectionStatus.textContent = result.message;
          renderConnections();
        } catch (error) { connectionStatus.textContent = String(error); }
      });
      actions.append(verify);
    }
    if (connection.providerId === "claude" && connection.optionId === "api") {
      const verify = document.createElement("button"); verify.type = "button"; verify.textContent = "Verificar";
      verify.addEventListener("click", async () => {
        verify.disabled = true; connectionStatus.textContent = "Consultando Anthropic Analytics por solicitação explícita…";
        try {
          const result = await window.__TAURI__.core.invoke("verify_provider_connection", { id: connection.id });
          verificationResults.set(connection.id, result);
          connectionStatus.textContent = result.message;
          renderConnections();
        } catch (error) { connectionStatus.textContent = String(error); }
      });
      actions.append(verify);
    }
    if (["magnific", "openrouter"].includes(connection.providerId) && connection.optionId === "credits") {
      const connect = document.createElement("button"); connect.type = "button";
      connect.textContent = connection.hasSecret ? "Reconectar" : "Conectar";
      connect.addEventListener("click", async () => {
        connect.disabled = true;
        connectionStatus.textContent = `Aguardando autorização OAuth do ${provider?.label ?? connection.providerId} no navegador…`;
        try {
          const result = await window.__TAURI__.core.invoke("connect_provider", { id: connection.id });
          verificationResults.set(connection.id, {
            connected: Boolean(result.windows?.length),
            message: result.windows?.length
              ? "OAuth aceito; saldo lido pelo MCP oficial e credencial protegida no perfil local"
              : result.error ?? "OAuth concluído, mas o provider não retornou saldo reconhecido"
          });
          connectionStatus.textContent = "Conta conectada; credencial protegida no perfil local.";
          await refreshMcpQuota(connection.providerId);
          await loadConnections();
        } catch (error) { connectionStatus.textContent = String(error); }
        finally { connect.disabled = false; }
      });
      actions.append(connect);
      if (connection.hasSecret) {
        const verify = document.createElement("button"); verify.type = "button"; verify.textContent = "Verificar";
        verify.addEventListener("click", async () => {
          verify.disabled = true;
          connectionStatus.textContent = `Consultando o saldo local de ${provider?.label ?? connection.providerId} pelo MCP…`;
          try {
            const result = await window.__TAURI__.core.invoke("verify_provider_connection", { id: connection.id });
            verificationResults.set(connection.id, result);
            connectionStatus.textContent = result.message;
            await refreshMcpQuota(connection.providerId);
            renderConnections();
          } catch (error) { connectionStatus.textContent = String(error); }
          finally { verify.disabled = false; }
        });
        actions.append(verify);
      }
    }
    const reinstall = document.createElement("button"); reinstall.type = "button"; reinstall.textContent = "Reinstalar";
    reinstall.addEventListener("click", () => void reinstallConnection(connection, reinstall));
    const edit = document.createElement("button"); edit.type = "button"; edit.textContent = "Editar";
    edit.addEventListener("click", () => showConnectionEditor(connection));
    const remove = document.createElement("button"); remove.type = "button"; remove.textContent = "Remover";
    remove.addEventListener("click", async () => {
      if (!window.confirm(`Remover “${connection.displayName}” e a credencial local desta conexão?`)) return;
      try { await window.__TAURI__.core.invoke("remove_provider_connection", { id: connection.id }); verificationResults.delete(connection.id); await loadConnections(); connectionStatus.textContent = "Conexão e credencial local removidas."; }
      catch (error) { connectionStatus.textContent = String(error); }
    });
    actions.append(reinstall, edit, remove); row.append(enabled, info, actions); connectionList.append(row);
  }
}

async function verifyConnectionById(connection) {
  const result = await window.__TAURI__.core.invoke("verify_provider_connection", { id: connection.id });
  verificationResults.set(connection.id, result);
  return result;
}

async function verifyAllConnections(statusTarget = connectionStatus, rerenderWelcome = false) {
  const active = connections.filter((item) => item.enabled);
  if (!active.length) {
    statusTarget.textContent = "Nenhuma conexão ativa para verificar.";
    return;
  }
  statusTarget.textContent = `Verificando ${active.length} conexão(ões)…`;
  let okCount = 0;
  for (const conn of active) {
    try {
      const result = await verifyConnectionById(conn);
      if (result.connected) okCount += 1;
    } catch (error) {
      verificationResults.set(conn.id, { connected: false, message: String(error) });
    }
  }
  renderConnections();
  if (rerenderWelcome) renderWelcomeProviders();
  statusTarget.textContent = `Verificação concluída: ${okCount}/${active.length} provedor(es) respondendo.`;
  void refreshAllProviders(true);
}

async function reinstallConnection(connection, button, rerenderWelcome = false) {
  const provider = connectionCatalog.find((item) => item.id === connection.providerId);
  const option = provider?.options.find((item) => item.id === connection.optionId);
  if (option && (option.requiresCredential || option.billingMode === "credits")) {
    if (welcomeDialog.open) welcomeDialog.close();
    if (!connectionDialog.open) connectionDialog.showModal();
    await loadConnections();
    showConnectionEditor(connection);
    connectionStatus.textContent = `Reconfigure ou reconecte ${connection.displayName}.`;
    return;
  }
  if (button) button.disabled = true;
  const statusTarget = rerenderWelcome ? welcomeStatus : connectionStatus;
  statusTarget.textContent = `Reinstalando ${connection.displayName}…`;
  try {
    await window.__TAURI__.core.invoke("remove_provider_connection", { id: connection.id });
    verificationResults.delete(connection.id);
    const freshId = crypto.randomUUID().replaceAll("-", "");
    const fresh = {
      id: freshId,
      providerId: connection.providerId,
      optionId: connection.optionId,
      displayName: connection.displayName,
      billingMode: connection.billingMode,
      enabled: true,
      accountLabel: connection.accountLabel ?? null,
      workspaceId: connection.workspaceId ?? null,
      endpoint: connection.endpoint ?? null,
    };
    await window.__TAURI__.core.invoke("save_provider_connection", { connection: fresh, secret: null });
    const result = await window.__TAURI__.core.invoke("verify_provider_connection", { id: freshId });
    verificationResults.set(freshId, result);
    await loadConnections();
    if (rerenderWelcome) renderWelcomeProviders();
    statusTarget.textContent = `${connection.displayName} reinstalado: ${result.message}`;
    void refreshAllProviders(true);
  } catch (error) {
    statusTarget.textContent = String(error);
  } finally {
    if (button) button.disabled = false;
  }
}
function updateOptionFields() {
  const provider = connectionCatalog.find((item) => item.id === connectionProvider.value);
  const option = provider?.options.find((item) => item.id === connectionOption.value);
  const isAnthropicApi = provider?.id === "claude" && option?.id === "api";
  $("#workspace-field").hidden = !isAnthropicApi;
  $("#secret-field").hidden = !option?.requiresCredential;
  $("#secret-hint").textContent = option?.requiresCredential
    ? editingConnection?.hasSecret ? "Deixe vazio para manter a chave protegida neste perfil local."
      : "A chave será protegida para este perfil Windows; o teste Analytics só consulta a API quando você solicitar."
    : "Somente os campos necessários ao método selecionado serão usados.";
}
function updateOptionChoices(providerId, selectedId) {
  const provider = connectionCatalog.find((item) => item.id === providerId);
  connectionOption.replaceChildren();
  for (const option of provider?.options ?? []) {
    const item = document.createElement("option"); item.value = option.id; item.textContent = `${option.label} · ${billingLabel(option.billingMode)}`;
    connectionOption.append(item);
  }
  if (selectedId) connectionOption.value = selectedId;
  updateOptionFields();
}
function showConnectionEditor(existing = null) {
  editingConnection = existing;
  $("#connection-editor-title").textContent = existing ? "Editar conexão local" : "Nova conexão local";
  connectionProvider.replaceChildren();
  for (const provider of connectionCatalog) {
    const item = document.createElement("option"); item.value = provider.id; item.textContent = provider.label;
    connectionProvider.append(item);
  }
  connectionProvider.disabled = Boolean(existing);
  connectionProvider.value = existing?.providerId ?? connectionCatalog[0]?.id ?? "";
  updateOptionChoices(connectionProvider.value, existing?.optionId);
  connectionOption.disabled = Boolean(existing);
  $("#connection-name").value = existing?.displayName ?? connectionCatalog.find((item) => item.id === connectionProvider.value)?.label ?? "";
  $("#connection-account").value = existing?.accountLabel ?? "";
  $("#connection-workspace").value = existing?.workspaceId ?? "";
  $("#connection-secret").value = "";
  connectionList.hidden = true;
  $("#add-connection").hidden = true;
  connectionEditor.hidden = false;
  $("#connection-name").focus();
}
function hideConnectionEditor() {
  editingConnection = null;
  $("#connection-secret").value = "";
  connectionEditor.hidden = true;
  connectionList.hidden = false;
  $("#add-connection").hidden = false;
}
connectionProvider.addEventListener("change", () => updateOptionChoices(connectionProvider.value));
connectionOption.addEventListener("change", updateOptionFields);
$("#add-connection").addEventListener("click", () => showConnectionEditor());
$("#cancel-connection").addEventListener("click", hideConnectionEditor);
$("#close-connections").addEventListener("click", () => connectionDialog.close());
connectionDialog.addEventListener("close", hideConnectionEditor);
$("#manage-connections").addEventListener("click", async () => {
  if (settingsDialog.open) settingsDialog.close();
  connectionDialog.showModal();
  try { await loadConnections(); connectionStatus.textContent = ""; }
  catch (error) { connectionStatus.textContent = String(error); }
});

const WELCOME_DISMISSED_KEY = "quotadesk.welcome.dismissed";
const welcomeDialog = $("#welcome-dialog");
const welcomeReadyList = $("#welcome-ready-list");
const welcomeMoreGrid = $("#welcome-more-grid");
const welcomeMoreToggle = $("#welcome-more-toggle");
const welcomeStatus = $("#welcome-status");

function createWelcomeLogo(providerId) {
  const logo = document.createElement("img");
  logo.className = "welcome-provider-logo";
  logo.src = `assets/logos/${providerId}.png`;
  logo.alt = "";
  logo.addEventListener("error", () => { logo.hidden = true; });
  return logo;
}

function activateWelcomeProvider(provider, option, button) {
  return activateProviderConnection(provider, option, button, welcomeStatus, renderWelcomeProviders);
}

async function activateProviderConnection(provider, option, button, statusTarget, rerender) {
  if (option.requiresCredential || option.billingMode === "credits") {
    // Keys and OAuth need the full editor; open it on top of everything else.
    if (welcomeDialog.open) welcomeDialog.close();
    if (settingsDialog.open) settingsDialog.close();
    connectionDialog.showModal();
    await loadConnections();
    showConnectionEditor();
    connectionProvider.value = provider.id;
    updateOptionChoices(provider.id);
    connectionOption.value = option.id;
    updateOptionFields();
    return;
  }
  button.disabled = true;
  statusTarget.textContent = `Ativando ${provider.label}…`;
  try {
    const existing = connections.find((item) => item.providerId === provider.id && item.optionId === option.id);
    if (existing) {
      await window.__TAURI__.core.invoke("set_provider_connection_enabled", { id: existing.id, enabled: true });
    } else {
      await window.__TAURI__.core.invoke("save_provider_connection", {
        connection: {
          id: crypto.randomUUID().replaceAll("-", ""),
          providerId: provider.id,
          optionId: option.id,
          displayName: option.label,
          billingMode: option.billingMode,
          enabled: true,
          accountLabel: null,
          workspaceId: null,
          endpoint: null,
        },
        secret: null,
      });
    }
    await loadConnections();
    rerender();
    statusTarget.textContent = `${provider.label} conectado.`;
    void refreshAllProviders(true);
  } catch (error) {
    statusTarget.textContent = String(error);
    button.disabled = false;
  }
}

function renderWelcomeProviders() {
  welcomeReadyList.replaceChildren();
  welcomeMoreGrid.replaceChildren();

  const activeByProvider = new Map();
  for (const conn of connections) {
    if (conn.enabled && !activeByProvider.has(conn.providerId)) {
      activeByProvider.set(conn.providerId, conn);
    }
  }

  for (const provider of connectionCatalog) {
    const active = activeByProvider.get(provider.id);
    const primaryOption = provider.options[0];
    if (active) {
      const row = document.createElement("div");
      row.className = "welcome-ready-row";
      const left = document.createElement("div");
      left.className = "welcome-provider-id";
      const name = document.createElement("span");
      name.className = "welcome-provider-name";
      name.textContent = provider.label;
      const meta = document.createElement("span");
      meta.className = "welcome-provider-meta";
      meta.textContent = active.displayName !== provider.label ? `· ${active.displayName}` : "";
      left.append(createWelcomeLogo(provider.id), name, meta);

      const badge = document.createElement("span");
      const verified = verificationResults.get(active.id);
      badge.className = verified && !verified.connected ? "welcome-ready-badge is-error" : "welcome-ready-badge";
      badge.textContent = verified
        ? (verified.connected ? "✓ Pronto" : "⚠ Atenção")
        : "✓ Ativo";
      if (verified?.message) badge.title = verified.message;

      const verifyBtn = document.createElement("button");
      verifyBtn.type = "button";
      verifyBtn.className = "welcome-mini-btn";
      verifyBtn.textContent = "Verificar";
      verifyBtn.addEventListener("click", async () => {
        verifyBtn.disabled = true;
        welcomeStatus.textContent = `Verificando ${provider.label}…`;
        try {
          const result = await verifyConnectionById(active);
          welcomeStatus.textContent = result.message;
          renderWelcomeProviders();
        } catch (error) {
          welcomeStatus.textContent = String(error);
        } finally {
          verifyBtn.disabled = false;
        }
      });

      const reinstallBtn = document.createElement("button");
      reinstallBtn.type = "button";
      reinstallBtn.className = "welcome-mini-btn";
      reinstallBtn.textContent = "Reinstalar";
      reinstallBtn.addEventListener("click", () => void reinstallConnection(active, reinstallBtn, true));

      const rightActions = document.createElement("div");
      rightActions.className = "welcome-ready-actions";
      rightActions.append(badge, verifyBtn, reinstallBtn);
      row.append(left, rightActions);
      welcomeReadyList.append(row);
    } else if (primaryOption) {
      const item = document.createElement("div");
      item.className = "welcome-more-item";
      const left = document.createElement("div");
      left.className = "welcome-provider-id";
      const name = document.createElement("span");
      name.className = "welcome-provider-name";
      name.textContent = provider.label;
      left.append(createWelcomeLogo(provider.id), name);

      const turnOn = document.createElement("button");
      turnOn.type = "button";
      turnOn.className = "welcome-turn-on";
      turnOn.textContent = "Ativar";
      turnOn.addEventListener("click", () => void activateWelcomeProvider(provider, primaryOption, turnOn));
      item.append(left, turnOn);
      welcomeMoreGrid.append(item);
    }
  }

  if (!welcomeReadyList.children.length) {
    const hint = document.createElement("div");
    hint.className = "welcome-provider-meta";
    hint.textContent = "Nenhum provedor ativo ainda. Ative os que deseja monitorar abaixo.";
    welcomeReadyList.append(hint);
  }
}

async function openWelcomeDialog() {
  welcomeDialog.showModal();
  try {
    await loadConnections();
    renderWelcomeProviders();
  } catch (error) {
    welcomeStatus.textContent = String(error);
  }
}

welcomeMoreToggle.addEventListener("click", () => {
  const nextHidden = !welcomeMoreGrid.hidden;
  welcomeMoreGrid.hidden = nextHidden;
  welcomeMoreToggle.setAttribute("aria-expanded", String(!nextHidden));
  const chevron = welcomeMoreToggle.querySelector(".welcome-chevron");
  if (chevron) chevron.textContent = nextHidden ? "⌄" : "⌃";
});

function dismissWelcomeDialog() {
  try { localStorage.setItem(WELCOME_DISMISSED_KEY, "1"); } catch {}
  welcomeDialog.close();
}

$("#close-welcome").addEventListener("click", dismissWelcomeDialog);
$("#welcome-continue").addEventListener("click", dismissWelcomeDialog);
$("#welcome-verify-all").addEventListener("click", () => void verifyAllConnections(welcomeStatus, true));
$("#verify-all-connections").addEventListener("click", () => void verifyAllConnections(connectionStatus, false));
$("#welcome-manage-connections").addEventListener("click", () => {
  dismissWelcomeDialog();
  $("#manage-connections").click();
});

if (!uiDemoMode && !localStorage.getItem(WELCOME_DISMISSED_KEY)) {
  void loadConnections().then(() => {
    if (!connections.length) void openWelcomeDialog();
  }).catch(() => {});
}
$("#save-connection").addEventListener("click", async () => {
  const provider = connectionCatalog.find((item) => item.id === connectionProvider.value);
  const option = provider?.options.find((item) => item.id === connectionOption.value);
  if (!provider || !option) return;
  const id = editingConnection?.id ?? crypto.randomUUID().replaceAll("-", "");
  const connection = {
    id, providerId: provider.id, optionId: option.id,
    displayName: $("#connection-name").value,
    billingMode: option.billingMode,
    enabled: editingConnection?.enabled ?? true,
    accountLabel: $("#connection-account").value || null,
    workspaceId: $("#connection-workspace").value || null,
    endpoint: editingConnection?.endpoint ?? null
  };
  const secretInput = $("#connection-secret");
  let secret = secretInput.value || null;
  try {
    await window.__TAURI__.core.invoke("save_provider_connection", { connection, secret });
  } catch (error) {
    connectionStatus.textContent = `${String(error)} A credencial foi limpa do formulário; informe-a novamente para tentar salvar.`;
    return;
  } finally {
    secretInput.value = "";
    secret = null;
  }
  verificationResults.delete(id);
  hideConnectionEditor();
  try {
    await loadConnections();
    connectionStatus.textContent = "Conexão salva neste perfil local. Limites disponíveis conforme o leitor migrado e o método escolhido.";
  } catch (error) {
    connectionStatus.textContent = `Conexão salva, mas a lista não foi atualizada: ${String(error)}`;
  }
});

loftAnimationReady = true;
render();
if (uiDemoMode) applyDemoData();
else { await refreshStatuses(); await refreshPendingSessions(); }
startLoftAnimation();
if (!uiDemoMode) setInterval(() => { if (panelVisible && visibleProviders.includes("figma")) void refreshFigmaHealth(); }, 15 * 60 * 1000);
scheduleProviderPolling(refreshIntervalSeconds);
setInterval(() => { if (turingEnabled) { turingFrame++; void pushTuringFrame(); } }, 125);
setInterval(async () => {
  if (!turingEnabled) return;
  await refreshTuringStatus();
  const pageCount = turingPagesCount();
  turingPage = (turingPage + 1) % pageCount;
  await pushTuringFrame();
}, 8000);
try { const p=await window.__TAURI__.core.invoke("local_profile"); $("#profile").textContent=`Perfil ${p.profile} · banco local isolado`; } catch { $("#profile").textContent="Perfil local isolado"; }

let pinned = false;
const pinToggle = $("#pin-toggle");
function updatePinButton() {
  pinToggle.classList.toggle("is-pinned", pinned);
  pinToggle.setAttribute("aria-pressed", String(pinned));
  pinToggle.title = pinned ? "Desafixar da frente das janelas" : "Sempre no topo";
  pinToggle.setAttribute("aria-label", pinToggle.title);
  const settingsSwitch = $("#pin-settings-toggle");
  settingsSwitch.setAttribute("aria-pressed", String(pinned));
  settingsSwitch.textContent = pinned ? "Ligado" : "Desligado";
}
$("#pin-settings-toggle").addEventListener("click", () => pinToggle.click());
pinToggle.addEventListener("click", async () => {
  try {
    const next = transitionPanelState({ pinned }, "toggle-pin");
    pinned = await window.__TAURI__.core.invoke("set_always_on_top", { enabled: next.pinned });
    updatePinButton();
  } catch (error) {
    pinToggle.title = `Não foi possível alterar: ${error}`;
  }
});
document.addEventListener("keydown", (event) => {
  if (event.key === "F5") {
    event.preventDefault();
    void requestManualRefresh();
  }
  if (event.key === "F11") {
    event.preventDefault();
    $("#compact-toggle")?.click();
  }
  if (
    event.key === "Escape" &&
    !$("#settings-dialog").open &&
    !$("#connections-dialog").open &&
    !$("#welcome-dialog")?.open &&
    !$("#exit-dialog")?.open
  ) {
    window.__TAURI__.core.invoke("hide_panel");
  }
});
try {
  const prefs = await window.__TAURI__.core.invoke("window_preferences");
  pinned = Boolean(prefs.always_on_top);
  positionLocked = Boolean(prefs.position_locked);
  sceneMode = ["cards", "retro"].includes(prefs.scene_mode) ? prefs.scene_mode : "loft";
  backgroundMode = prefs.background_mode === "night" ? "night" : "dynamic";
  animatePersonas = prefs.animate_personas !== false;
  animateMonitors = prefs.animate_monitors !== false;
  weatherEnabled = !uiDemoMode && Boolean(prefs.weather_enabled);
  weatherCity = prefs.weather_city ?? null;
  weatherUnit = prefs.weather_unit === "f" ? "f" : "c";
  cardDensity = prefs.card_density ?? {}; hiddenWindows = prefs.hidden_windows ?? {};
  $("#weather-unit").value = weatherUnit;
  showWeatherPlace();
  syncAppearanceControls();
  turingEnabled = !uiDemoMode && Boolean(prefs.turing_enabled);
  turingLandscape = Boolean(prefs.turing_landscape);
  notifyPending = prefs.notify_pending !== false;
  soundOnAttention = prefs.sound_on_attention === true;
  notifyRenewals = prefs.notify_renewals !== false;
  refreshIntervalSeconds = [15, 30, 60].includes(Number(prefs.refresh_interval_seconds)) ? Number(prefs.refresh_interval_seconds) : 15;
  $("#refresh-interval").value = String(refreshIntervalSeconds);
  scheduleProviderPolling(refreshIntervalSeconds);
  antigravityGroup = prefs.antigravity_group ?? null;
  providerOrder = Array.isArray(prefs.provider_order) && prefs.provider_order.length === order.length ? prefs.provider_order : [...order];
  visibleProviders = Array.isArray(prefs.visible_providers) ? prefs.visible_providers : [...order];
  applyProviderPreferences();
  lastPersistedAntigravityGroup = antigravityGroup;
  preferencesLoaded = true;
  updatePinButton();
  updatePositionLock();
  updatePendingNotificationsButton();
  updateAttentionSoundButton();
  updateRenewalNotificationsButton();
  updateTuringLandscapeButton();
  showHeader = prefs.show_header !== false;
  uiScale = Number(prefs.ui_scale) || 1;
  borderGlow = prefs.border_glow ?? "normal";
  textFont = prefs.text_font ?? "roboto";
  titleFont = prefs.title_font ?? "exo2";
  applyLookPreferences();
  if (!uiDemoMode) await refreshTuringStatus();
  if (turingEnabled) await pushTuringFrame();
} catch { updatePinButton(); }
startLoftAnimation();
if (weatherEnabled) applyWeatherState(true);
providerUiReady = true;
refreshRequestedWhileLoading = false;
void refreshAllProviders();
let compact = false;
const compactToggle = $("#compact-toggle");
function updateCompactButton() {
  document.body.classList.toggle("is-compact", compact);
  compactToggle.classList.toggle("is-compact", compact);
  compactToggle.setAttribute("aria-pressed", String(compact));
  compactToggle.title = compact ? "Expandir janela" : "Compactar janela";
  compactToggle.setAttribute("aria-label", compactToggle.title);
  compactToggle.querySelector(".compact-symbol").src = compact ? "icons/lucide/maximize.svg" : "icons/lucide/chevron-up.svg";
  $("#panel-resolution").value = compact ? "compact" : "desktop";
}
$("#panel-resolution").addEventListener("change", (event) => {
  if ((event.target.value === "compact") !== compact) compactToggle.click();
});
compactToggle.addEventListener("click", async () => {
  try {
    const next = transitionPanelState({ compact }, "toggle-compact");
    compact = await window.__TAURI__.core.invoke("set_compact", { enabled: next.compact });
    updateCompactButton();
  } catch (error) {
    compactToggle.title = `Não foi possível redimensionar: ${error}`;
  }
});
$("#minimize-window").addEventListener("click", () => window.__TAURI__.core.invoke("minimize_panel"));
$("#minimize-header").addEventListener("click", () => window.__TAURI__.core.invoke("minimize_panel"));
try {
  const prefs = await window.__TAURI__.core.invoke("window_preferences");
  compact = Boolean(prefs.compact);
  updateCompactButton();
} catch { updateCompactButton(); }

function applyProviderPreferences() {
  for (const id of providerOrder) {
    const card = providerCards.get(id)?.card;
    if (!card) continue;
    card.hidden = !visibleProviders.includes(id);
    $("#providers").append(card);
  }
  const pageCount = turingPagesCount();
  turingPage = Math.min(turingPage, pageCount - 1);
  lastTuringFrameKey = null;
  render();
  if (turingEnabled) void pushTuringFrame();
}

const settingsDialog = $("#settings-dialog");
const providerSettingsList = $("#provider-settings-list");
let dockEnabled = false, dockPinned = false;
function syncAppearanceControls() {
  document.body.classList.toggle("is-cards-only", sceneMode === "cards");
  $("#scene-mode").value = sceneMode;
  $("#background-mode").value = backgroundMode;
  for (const [id, enabled] of [["animate-personas-toggle", animatePersonas], ["animate-monitors-toggle", animateMonitors]]) {
    const button = $("#" + id); button.textContent = enabled ? "Ligada" : "Desligada"; button.setAttribute("aria-pressed", String(enabled));
  }
  const weatherToggle = $("#weather-enabled-toggle"); weatherToggle.textContent = uiDemoMode ? "Simulado" : weatherEnabled ? "Ligado" : "Desligado"; weatherToggle.setAttribute("aria-pressed", String(weatherEnabled));
  $("#weather-enabled-toggle").disabled = uiDemoMode || weatherBusy;
  $("#weather-city-save").disabled = uiDemoMode || weatherBusy;
  if (uiDemoMode) $("#weather-status").textContent = weatherSnapshot ? describeWeather(weatherSnapshot) + " · demonstração, sem consulta à rede." : "Clima simulado; não consulta a rede.";
}

async function saveAppearancePreferences() {
  const status = $("#settings-status");
  try {
    const prefs = await window.__TAURI__.core.invoke("set_visual_preferences", {
      sceneMode, backgroundMode, animatePersonas, animateMonitors,
    });
    sceneMode = prefs.scene_mode; backgroundMode = prefs.background_mode;
    animatePersonas = prefs.animate_personas; animateMonitors = prefs.animate_monitors;
    syncAppearanceControls(); startLoftAnimation(); render();
    status.textContent = "Aparência e animações salvas neste perfil local.";
  } catch (error) { status.textContent = "Não foi possível salvar a aparência: " + error; }
}

$("#scene-mode").addEventListener("change", () => { sceneMode = $("#scene-mode").value; void saveAppearancePreferences(); });
$("#background-mode").addEventListener("change", () => { backgroundMode = $("#background-mode").value; void saveAppearancePreferences(); });
$("#animate-personas-toggle").addEventListener("click", () => { animatePersonas = !animatePersonas; void saveAppearancePreferences(); });
$("#animate-monitors-toggle").addEventListener("click", () => { animateMonitors = !animateMonitors; void saveAppearancePreferences(); });

function describeWeather(snapshot) {
  const code = snapshot.weather_code;
  const condition = code === 0 ? "céu limpo" : code <= 2 ? "parcialmente nublado" : code === 3 ? "nublado" : code === 45 || code === 48 ? "neblina" : code <= 57 ? "garoa" : code <= 67 || (code >= 80 && code <= 82) ? "chuva" : code <= 77 ? "neve" : code >= 95 ? "tempestade" : "nublado";
  return condition + (snapshot.temperature_c == null ? "" : " · " + formatTemperature(snapshot.temperature_c, weatherUnit)) + (snapshot.source ? ` · via ${snapshot.source}` : "");
}

// Every change of switch or place bumps the generation, so a slow reading started before it
// (retries and the fallback can take seconds) is discarded instead of repainting stale weather.
async function refreshSceneWeather() {
  if (uiDemoMode || !weatherEnabled) return;
  const generation = weatherGeneration;
  try {
    const snapshot = await window.__TAURI__.core.invoke("refresh_weather");
    if (generation !== weatherGeneration || !weatherEnabled) return;
    weatherSnapshot = snapshot;
    if (weatherSnapshot) $("#weather-status").textContent = `Agora: ${describeWeather(weatherSnapshot)}`;
    lastTuringFrameKey = null; render(); if (turingEnabled) void pushTuringFrame();
  } catch (error) {
    if (generation === weatherGeneration && weatherEnabled) $("#weather-status").textContent = String(error);
  }
}

/** The single place that applies the saved weather state to the switch, the timer and the scene. */
function applyWeatherState(enabled) {
  weatherGeneration += 1;
  weatherEnabled = Boolean(enabled);
  clearInterval(weatherTimer); weatherTimer = null;
  weatherSnapshot = null;
  syncAppearanceControls();
  lastTuringFrameKey = null; render(); if (turingEnabled) void pushTuringFrame();
  if (weatherEnabled) {
    $("#weather-status").textContent = "Atualizando o clima…";
    weatherTimer = setInterval(() => void refreshSceneWeather(), 30 * 60 * 1000);
    void refreshSceneWeather();
  } else {
    $("#weather-status").textContent = "Desligado. O céu segue a hora local.";
  }
}

/** Runs one weather change at a time and locks its controls meanwhile, so clicks cannot interleave. */
async function runWeatherChange(change) {
  if (weatherBusy) return;
  weatherBusy = true;
  setWeatherControlsBusy(true);
  try { await change(); }
  catch (error) { $("#weather-status").textContent = String(error); }
  finally { weatherBusy = false; setWeatherControlsBusy(false); }
}

function setWeatherControlsBusy(busy) {
  for (const control of [$("#weather-enabled-toggle"), $("#weather-city-save"), $("#weather-unit"), ...document.querySelectorAll(".weather-result")])
    control.disabled = busy || uiDemoMode;
}

function showWeatherPlace() {
  $("#weather-place").textContent = weatherCity ?? "Nenhum local escolhido";
}

function showWeatherResults(places) {
  const list = $("#weather-results");
  list.replaceChildren();
  for (const place of places) {
    const option = document.createElement("button");
    option.type = "button"; option.className = "weather-result"; option.setAttribute("role", "option");
    const name = document.createElement("span"); name.textContent = place.city;
    const coords = document.createElement("small"); coords.textContent = `${place.latitude.toFixed(2)}, ${place.longitude.toFixed(2)}`;
    option.append(name, coords);
    option.addEventListener("click", () => void chooseWeatherPlace(place));
    list.append(option);
  }
  list.hidden = places.length === 0;
}

function chooseWeatherPlace(place) {
  return runWeatherChange(async () => {
    const prefs = await window.__TAURI__.core.invoke("set_weather_location", { city: place.city, latitude: place.latitude, longitude: place.longitude });
    // Picking a place switches the weather on; the switch above turns it off again.
    weatherCity = prefs.weather_city;
    showWeatherResults([]); $("#weather-city").value = ""; showWeatherPlace();
    applyWeatherState(prefs.weather_enabled);
  });
}

$("#weather-search-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = $("#weather-city").value.trim();
  if (!text) { $("#weather-status").textContent = "Digite uma cidade ou as coordenadas."; return; }
  const coordinates = parseCoordinates(text);
  if (coordinates) {
    // Typed coordinates never go through the name search.
    showWeatherResults([{ city: `Coordenadas ${coordinates.latitude.toFixed(2)}, ${coordinates.longitude.toFixed(2)}`, ...coordinates }]);
    $("#weather-status").textContent = "Confirme o local abaixo.";
    return;
  }
  await runWeatherChange(async () => {
    $("#weather-status").textContent = "Buscando no Open-Meteo…";
    try {
      const language = (navigator.language || "pt").slice(0, 2).toLowerCase();
      const places = await window.__TAURI__.core.invoke("search_weather_places", { query: text, language });
      showWeatherResults(places);
      $("#weather-status").textContent = places.length === 1 ? "Confirme o local abaixo." : `${places.length} lugares encontrados. Escolha o seu.`;
    } catch (error) { showWeatherResults([]); throw error; }
  });
});

$("#weather-unit").addEventListener("change", (event) => void runWeatherChange(async () => {
  try {
    weatherUnit = await window.__TAURI__.core.invoke("set_weather_unit", { unit: event.target.value });
  } catch (error) { event.target.value = weatherUnit; throw error; }
  if (weatherSnapshot) $("#weather-status").textContent = `Agora: ${describeWeather(weatherSnapshot)}`;
  lastTuringFrameKey = null; render(); if (turingEnabled) void pushTuringFrame();
}));

$("#weather-enabled-toggle").addEventListener("click", () => void runWeatherChange(async () => {
  const saved = await window.__TAURI__.core.invoke("set_weather_enabled", { enabled: !weatherEnabled });
  applyWeatherState(saved);
}));

function renderProviderSettings() {
  providerSettingsList.replaceChildren();
  const status = $("#settings-status");
  providerOrder.forEach((id, index) => {
    const row = document.createElement("div");
    row.className = "provider-setting-row";
    const identity = document.createElement("div");
    identity.className = "provider-setting-identity";
    const logo = createWelcomeLogo(id);
    const text = document.createElement("div");
    text.className = "setting-label";
    const title = document.createElement("strong");
    title.textContent = labels[id] ?? id;
    const hint = document.createElement("small");
    const catalogEntry = connectionCatalog.find((item) => item.id === id);
    const active = connections.find((item) => item.providerId === id && item.enabled);
    const verified = active ? verificationResults.get(active.id) : null;
    // Plain words for the end user; details stay in the advanced connections screen.
    hint.textContent = !catalogEntry ? "Não precisa de conta"
      : active ? (verified ? (verified.connected ? "Conectado e lendo a cota" : verified.message) : "Conectado")
        : "Sem conexão";
    if (verified && !verified.connected) hint.classList.add("is-warning");
    text.append(title, hint);
    identity.append(logo, text);

    const actions = document.createElement("div");
    actions.className = "provider-order-actions";
    if (catalogEntry && !active && catalogEntry.options[0]) {
      const connect = document.createElement("button");
      connect.type = "button"; connect.className = "setting-button"; connect.textContent = "Conectar";
      connect.addEventListener("click", () => void activateProviderConnection(catalogEntry, catalogEntry.options[0], connect, status, renderProviderSettings));
      actions.append(connect);
    }
    for (const [step, glyph, name] of [[-1, "↑", "Mover para cima"], [1, "↓", "Mover para baixo"]]) {
      const button = document.createElement("button");
      button.type = "button"; button.className = "order-button"; button.textContent = glyph; button.title = name;
      button.setAttribute("aria-label", `${name}: ${labels[id]}`);
      button.disabled = step < 0 ? index === 0 : index === providerOrder.length - 1;
      button.addEventListener("click", async () => {
        const next = [...providerOrder];
        [next[index], next[index + step]] = [next[index + step], next[index]];
        await saveProviderPreferences(next, visibleProviders);
      });
      actions.append(button);
    }
    const visible = visibleProviders.includes(id);
    const toggle = document.createElement("button");
    toggle.type = "button"; toggle.className = "switch";
    toggle.textContent = visible ? "Ligado" : "Desligado";
    toggle.setAttribute("aria-pressed", String(visible));
    toggle.setAttribute("aria-label", `Mostrar ${labels[id]} no painel`);
    toggle.addEventListener("click", async () => {
      const next = visible ? visibleProviders.filter((value) => value !== id) : [...visibleProviders, id];
      await saveProviderPreferences(providerOrder, next);
    });
    actions.append(toggle);
    row.append(identity, actions);
    providerSettingsList.append(row);
  });
}

async function saveProviderPreferences(nextOrder, nextVisible) {
  const status = $("#settings-status");
  try {
    const saved = await window.__TAURI__.core.invoke("set_provider_preferences", { order: nextOrder, visibleProviders: nextVisible });
    providerOrder = saved.provider_order;
    visibleProviders = saved.visible_providers;
    applyProviderPreferences();
    renderProviderSettings();
    void refreshAllProviders();
    status.textContent = "Ferramentas do painel salvas.";
  } catch (error) {
    status.textContent = `Não foi possível salvar: ${error}`;
    renderProviderSettings();
  }
}

function renderDockSettings() {
  const enabled = $("#dock-enabled-toggle"), pinned = $("#dock-pinned-toggle");
  enabled.textContent = dockEnabled ? "Ligado" : "Desligado";
  enabled.setAttribute("aria-pressed", String(dockEnabled));
  pinned.textContent = dockPinned ? "Ligado" : "Desligado";
  pinned.setAttribute("aria-pressed", String(dockPinned));
  for (const id of ["dock-monitor", "dock-edge", "dock-style", "dock-pinned-toggle"])
    $("#" + id).disabled = !dockEnabled;
}

async function refreshDockSettings() {
  const [prefs, monitors] = await Promise.all([
    window.__TAURI__.core.invoke("window_preferences"),
    window.__TAURI__.core.invoke("edge_dock_monitors")
  ]);
  dockEnabled = Boolean(prefs.dock_enabled);
  dockPinned = Boolean(prefs.dock_pinned);
  const monitorSelect = $("#dock-monitor"), prior = prefs.dock_monitor;
  monitorSelect.replaceChildren();
  for (const monitor of monitors) {
    const option = document.createElement("option");
    option.value = monitor.id; option.textContent = monitor.label;
    monitorSelect.append(option);
  }
  monitorSelect.value = prior && monitors.some((monitor) => monitor.id === prior) ? prior : (monitors[0]?.id ?? "");
  $("#dock-edge").value = prefs.dock_edge ?? "right";
  $("#dock-style").value = prefs.dock_style ?? "notch";
  renderDockSettings();
}

async function saveDockSettings(overrides = {}) {
  const status = $("#settings-status");
  const next = {
    enabled: overrides.enabled ?? dockEnabled,
    pinned: overrides.pinned ?? dockPinned,
    edge: $("#dock-edge").value,
    monitor: $("#dock-monitor").value || null,
    style: $("#dock-style").value
  };
  try {
    const prefs = await window.__TAURI__.core.invoke("set_edge_dock_settings", next);
    dockEnabled = Boolean(prefs.dock_enabled);
    dockPinned = Boolean(prefs.dock_pinned);
    renderDockSettings();
    status.textContent = dockEnabled ? "Barra lateral ativa neste perfil local." : "Barra lateral desligada.";
  } catch (error) {
    status.textContent = `Não foi possível atualizar a barra lateral: ${error}`;
    await refreshDockSettings().catch(() => {});
  }
}

async function openSettings() {
  activateSettingsTab(activeSettingsTab);
  if (!settingsDialog.open) settingsDialog.showModal();
  renderProviderSettings();
  if (!uiDemoMode) void loadConnections().then(renderProviderSettings).catch(() => {});
  try {
    const info = await window.__TAURI__.core.invoke("app_build_info");
    $("#build-version").textContent = info.version;
    $("#build-target").textContent = `· ${info.target}`;
    const epoch = Number(info.build_epoch);
    $("#build-time").textContent = Number.isFinite(epoch)
      ? ` · compilada em ${new Intl.DateTimeFormat("pt-BR", { dateStyle: "short", timeStyle: "medium", timeZone: "UTC" }).format(new Date(epoch * 1000))} UTC`
      : "";
    await refreshStartupSetting(info.startup_setting_available);
  } catch { $("#build-version").textContent = "indisponível"; }
  await refreshDockSettings().catch((error) => { $("#settings-status").textContent = `Não foi possível carregar monitores: ${error}`; });
  await refreshTuringStatus();
}
// The dock's own right-click menu and drag change these settings too; keep the Monitores tab in step.
void window.__TAURI__.event.listen("quotadesk:dock-changed", () => {
  if (settingsDialog.open) void refreshDockSettings().catch(() => {});
}).catch(() => {});
let activeSettingsTab = "geral";
function activateSettingsTab(tab) {
  const valid = new Set(["geral", "conexoes", "monitores", "aparencia", "avisos", "dados"]);
  activeSettingsTab = valid.has(tab) ? tab : "geral";
  for (const button of document.querySelectorAll("[data-settings-tab]")) {
    const selected = button.dataset.settingsTab === activeSettingsTab;
    button.setAttribute("aria-selected", String(selected));
    button.tabIndex = selected ? 0 : -1;
  }
  for (const page of document.querySelectorAll("[data-settings-page]"))
    page.hidden = !isSettingsPageVisible(page.dataset.settingsPage, activeSettingsTab);
}
for (const button of document.querySelectorAll("[data-settings-tab]")) {
  button.addEventListener("click", () => activateSettingsTab(button.dataset.settingsTab));
  button.addEventListener("keydown", (event) => {
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const tabs = [...document.querySelectorAll("[data-settings-tab]")];
    const index = tabs.indexOf(button);
    const nextIndex = event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1
      : (index + (event.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length;
    tabs[nextIndex].focus();
    activateSettingsTab(tabs[nextIndex].dataset.settingsTab);
  });
}
activateSettingsTab(activeSettingsTab);
$("#settings-open").addEventListener("click", () => void openSettings());
settingsHandlerReady = true;
if (traySettingsRequested) void openSettings();
$("#close-settings").addEventListener("click", () => settingsDialog.close());
$("#connections-settings").addEventListener("click", () => { $("#connections-dialog").close(); void openSettings(); });
settingsDialog.addEventListener("click", (event) => { if (event.target === settingsDialog) settingsDialog.close(); });
$("#dock-enabled-toggle").addEventListener("click", () => void saveDockSettings({ enabled: !dockEnabled }));
$("#dock-pinned-toggle").addEventListener("click", () => void saveDockSettings({ pinned: !dockPinned }));
for (const id of ["dock-monitor", "dock-edge", "dock-style"])
  $("#" + id).addEventListener("change", () => void saveDockSettings());
function updateTuringLandscapeButton() {
  const button = $("#turing-landscape-toggle");
  button.textContent = turingLandscape ? "Ligado" : "Desligado";
  button.setAttribute("aria-pressed", String(turingLandscape));
}
$("#turing-landscape-toggle").addEventListener("click", async () => {
  try {
    turingLandscape = await window.__TAURI__.core.invoke("set_turing_landscape", { landscape: !turingLandscape });
    updateTuringLandscapeButton();
    lastTuringFrameKey = null;
    if (turingEnabled) await pushTuringFrame();
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar a posição da tela: ${error}`;
  }
});
$("#add-provider-guide").addEventListener("click", async () => {
  try { await window.__TAURI__.core.invoke("open_guide", { topic: "add-provider" }); }
  catch (error) { connectionStatus.textContent = String(error); }
});
$("#refresh-now").addEventListener("click", () => void requestManualRefresh());

function applyLookPreferences() {
  document.body.classList.toggle("header-hidden", !showHeader);
  document.body.dataset.glow = borderGlow;
  document.documentElement.style.setProperty("--font-text", TEXT_FONTS[textFont] ?? TEXT_FONTS.roboto);
  document.documentElement.style.setProperty("--font-title", TITLE_FONTS[titleFont] ?? TITLE_FONTS.exo2);
  const header = $("#show-header-toggle");
  header.textContent = showHeader ? "Ligado" : "Desligado";
  header.setAttribute("aria-pressed", String(showHeader));
  $("#ui-scale").value = String(uiScale);
  $("#border-glow").value = borderGlow;
  $("#text-font").value = textFont;
  $("#title-font").value = titleFont;
}
async function saveLookPreferences(change) {
  const next = { showHeader, uiScale, borderGlow, textFont, titleFont, ...change };
  try {
    const prefs = await window.__TAURI__.core.invoke("set_look_preferences", { look: next });
    showHeader = prefs.show_header; uiScale = Number(prefs.ui_scale) || 1; borderGlow = prefs.border_glow;
    textFont = prefs.text_font; titleFont = prefs.title_font;
    $("#settings-status").textContent = "Aparência salva.";
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar a aparência: ${error}`;
  }
  applyLookPreferences();
}
$("#show-header-toggle").addEventListener("click", () => void saveLookPreferences({ showHeader: !showHeader }));
$("#ui-scale").addEventListener("change", (event) => void saveLookPreferences({ uiScale: Number(event.target.value) }));
$("#border-glow").addEventListener("change", (event) => void saveLookPreferences({ borderGlow: event.target.value }));
$("#text-font").addEventListener("change", (event) => void saveLookPreferences({ textFont: event.target.value }));
$("#title-font").addEventListener("change", (event) => void saveLookPreferences({ titleFont: event.target.value }));
renderProviderSettings();

function updatePositionLock() {
  const titlebar = $(".titlebar"), brand = $(".brand"), button = $("#position-lock-toggle");
  for (const element of [titlebar, brand]) {
    if (positionLocked) element.removeAttribute("data-tauri-drag-region");
    else element.setAttribute("data-tauri-drag-region", "");
  }
  document.body.classList.toggle("position-locked", positionLocked);
  const headerButton = $("#position-lock-header");
  headerButton.classList.toggle("is-active", positionLocked);
  headerButton.setAttribute("aria-pressed", String(positionLocked));
  headerButton.title = positionLocked ? "Desafixar posição" : "Fixar posição";
  headerButton.querySelector("img").src = "icons/lucide/pin.svg";
  if (button) {
    button.textContent = positionLocked ? "Ligado" : "Desligado";
    button.setAttribute("aria-pressed", String(positionLocked));
  }
}

function updatePendingNotificationsButton() {
  const button = $("#pending-notifications-toggle");
  if (!button) return;
  button.textContent = notifyPending ? "Ligado" : "Desligado";
  button.setAttribute("aria-pressed", String(notifyPending));
}

function updateRenewalNotificationsButton() {
  const button = $("#renewal-notifications-toggle");
  if (!button) return;
  button.textContent = notifyRenewals ? "Ligado" : "Desligado";
  button.setAttribute("aria-pressed", String(notifyRenewals));
}

function updateAttentionSoundButton() {
  const button = $("#attention-sound-toggle");
  if (button) {
    button.textContent = soundOnAttention ? "Ligado" : "Desligado";
    button.setAttribute("aria-pressed", String(soundOnAttention));
  }
  const headerButton = $("#sound-header-toggle");
  headerButton.classList.toggle("is-active", soundOnAttention);
  headerButton.setAttribute("aria-pressed", String(soundOnAttention));
  headerButton.title = soundOnAttention ? "Desativar som ao pedir atenção" : "Ativar som ao pedir atenção";
  headerButton.querySelector("img").src = `icons/lucide/${soundOnAttention ? "volume-2" : "volume-x"}.svg`;
}

$("#sound-header-toggle").addEventListener("click", () => $("#attention-sound-toggle").click());
$("#position-lock-header").addEventListener("click", () => $("#position-lock-toggle").click());
const exitDialog = $("#exit-dialog");
const exitStartupCheckbox = $("#exit-startup-checkbox");
const exitStartupNote = $("#exit-startup-note");
const exitConfirmButton = $("#exit-confirm");
let exitStartupAvailable = false;

async function openExitDialog() {
  exitConfirmButton.disabled = false;
  exitStartupCheckbox.disabled = true;
  exitStartupCheckbox.checked = false;
  exitStartupNote.textContent = "Verificando preferência de inicialização…";
  exitDialog.showModal();
  try {
    const info = await window.__TAURI__.core.invoke("app_build_info");
    exitStartupAvailable = Boolean(info?.startup_setting_available);
    if (!exitStartupAvailable) {
      exitStartupNote.textContent = "Opção de inicialização automática disponível apenas no pacote Windows Release.";
      return;
    }
    const enabled = await window.__TAURI__.core.invoke("startup_is_enabled");
    exitStartupCheckbox.checked = Boolean(enabled);
    exitStartupCheckbox.disabled = false;
    exitStartupNote.textContent = "Preferência aplicada ao usuário atual do Windows.";
  } catch (error) {
    exitStartupAvailable = false;
    exitStartupNote.textContent = `Não foi possível ler a inicialização: ${error}`;
  }
}

$("#exit-app").addEventListener("click", () => void openExitDialog());
$("#close-exit").addEventListener("click", () => exitDialog.close());
$("#exit-cancel").addEventListener("click", () => exitDialog.close());
exitConfirmButton.addEventListener("click", async () => {
  exitConfirmButton.disabled = true;
  if (exitStartupAvailable) {
    try {
      await window.__TAURI__.core.invoke("startup_set_enabled", { enabled: exitStartupCheckbox.checked });
    } catch (error) {
      exitStartupNote.textContent = `Falha ao salvar inicialização: ${error}`;
      exitConfirmButton.disabled = false;
      return;
    }
  }
  await window.__TAURI__.core.invoke("exit_application");
});
document.querySelector(".titlebar")?.addEventListener("mousedown", (event) => {
  if (event.button !== 0 || positionLocked) return;
  if (event.target.closest("button, a, input, select")) return;
  void window.__TAURI__?.window?.getCurrentWindow?.().startDragging?.();
});

$("#pending-notifications-toggle").addEventListener("click", async () => {
  const button = $("#pending-notifications-toggle");
  button.disabled = true;
  try {
    notifyPending = await window.__TAURI__.core.invoke("set_pending_notifications", { enabled: !notifyPending });
    updatePendingNotificationsButton();
    $("#settings-status").textContent = "Preferência de avisos salva neste perfil local.";
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar os avisos: ${error}`;
  } finally { button.disabled = false; }
});

$("#attention-sound-toggle").addEventListener("click", async () => {
  const button = $("#attention-sound-toggle");
  button.disabled = true;
  try {
    const enabled = !soundOnAttention;
    if (enabled && !(await enableAttentionSound())) throw new Error("Áudio indisponível nesta versão do Windows WebView.");
    soundOnAttention = await window.__TAURI__.core.invoke("set_attention_sound", { enabled });
    updateAttentionSoundButton();
    if (soundOnAttention) await playAttentionSound();
    $("#settings-status").textContent = "Preferência de som salva neste perfil local.";
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar o som: ${error}`;
  } finally { button.disabled = false; }
});

$("#renewal-notifications-toggle").addEventListener("click", async () => {
  const button = $("#renewal-notifications-toggle");
  button.disabled = true;
  try {
    notifyRenewals = await window.__TAURI__.core.invoke("set_renewal_notifications", { enabled: !notifyRenewals });
    updateRenewalNotificationsButton();
    $("#settings-status").textContent = "Preferência de avisos salva neste perfil local.";
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar os avisos: ${error}`;
  } finally { button.disabled = false; }
});

$("#refresh-interval").addEventListener("change", async (event) => {
  const select = event.target;
  const previous = refreshIntervalSeconds;
  select.disabled = true;
  try {
    refreshIntervalSeconds = await window.__TAURI__.core.invoke("set_refresh_interval", { seconds: Number(select.value) });
    select.value = String(refreshIntervalSeconds);
    scheduleProviderPolling(refreshIntervalSeconds);
    $("#settings-status").textContent = "Intervalo salvo neste perfil local.";
  } catch (error) {
    select.value = String(previous);
    $("#settings-status").textContent = `NÃ£o foi possÃ­vel salvar o intervalo: ${error}`;
  } finally { select.disabled = false; }
});

$("#position-lock-toggle").addEventListener("click", async () => {
  const button = $("#position-lock-toggle");
  button.disabled = true;
  try {
    const next = transitionPanelState({ positionLocked }, "toggle-position-lock");
    positionLocked = await window.__TAURI__.core.invoke("set_position_locked", { locked: next.positionLocked });
    updatePositionLock();
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível alterar o bloqueio da posição: ${error}`;
  } finally { button.disabled = false; }
});

async function refreshStartupSetting(available) {
  const button = $("#startup-toggle"), note = $("#startup-note");
  if (!available) {
    button.disabled = true;
    button.textContent = "Indisponível nesta build";
    note.textContent = "Disponível só na versão instalada do QuotaDesk.";
    return;
  }
  try {
    const enabled = await window.__TAURI__.core.invoke("startup_is_enabled");
    button.disabled = false;
    button.textContent = enabled ? "Ligada" : "Desligada";
    button.setAttribute("aria-pressed", String(enabled));
    note.textContent = "Abre o QuotaDesk quando você entra no Windows";
  } catch (error) {
    button.disabled = true;
    button.textContent = "Indisponível";
    note.textContent = `Não foi possível ler a configuração: ${error}`;
  }
}

async function refreshAllProviders(force = false) {
  if (uiDemoMode) { applyDemoData(); return; }
  const requests = [
    refreshStatuses(force && visibleProviders.includes("claude")),
    refreshPendingSessions(),
  ];
  if (visibleProviders.includes("codex")) requests.push(refreshProviderQuota("codex", "codex_quota", force));
  if (visibleProviders.includes("claude")) requests.push(refreshProviderQuota("claude", "claude_quota", force));
  if (visibleProviders.includes("antigravity") || turingEnabled) requests.push(refreshAntigravity(force));
  if (visibleProviders.includes("figma")) requests.push(refreshFigmaHealth());
  if (visibleProviders.includes("magnific")) requests.push(refreshMcpQuota("magnific"));
  if (visibleProviders.includes("openrouter")) requests.push(refreshMcpQuota("openrouter"));
  if (turingEnabled) requests.push(pushTuringFrame());
  await Promise.allSettled(requests);
  markProvidersRefreshed();
}

function markProvidersRefreshed() {
  const label = $("#last-refresh");
  if (label) label.textContent = new Date().toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

async function requestManualRefresh() {
  const button = $("#refresh-providers");
  if (button.disabled) return;
  button.disabled = true;
  button.classList.add("is-refreshing");
  button.setAttribute("aria-busy", "true");
  try {
    await refreshAllProviders(true);
  } finally {
    button.classList.remove("is-refreshing");
    button.removeAttribute("aria-busy");
    button.disabled = false;
    nextPollDeadline = Date.now() + refreshIntervalSeconds * 1000;
    updateRefreshRing();
    button.classList.add("is-fresh-flash");
    setTimeout(() => button.classList.remove("is-fresh-flash"), 900);
  }
}

$("#refresh-providers").addEventListener("click", () => void requestManualRefresh());

$("#startup-toggle").addEventListener("click", async () => {
  const button = $("#startup-toggle");
  button.disabled = true;
  try {
    const enabled = await window.__TAURI__.core.invoke("startup_is_enabled");
    await window.__TAURI__.core.invoke("startup_set_enabled", { enabled: !enabled });
    await refreshStartupSetting(true);
  } catch (error) {
    $("#startup-note").textContent = `Não foi possível alterar: ${error}`;
    button.disabled = false;
  }
});

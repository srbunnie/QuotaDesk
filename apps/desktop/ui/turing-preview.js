const invoke = (name, args = {}) => window.__TAURI__.core.invoke(name, args);
const frameEl = document.querySelector("#sim-frame");
const infoEl = document.querySelector("#sim-info");
const prevBtn = document.querySelector("#sim-prev");
const nextBtn = document.querySelector("#sim-next");
const zoomSelect = document.querySelector("#sim-zoom");

const TOOLBAR_H = 36;
let frameWidth = 480;
let frameHeight = 320;
let zoom = 1;
let lastWindowW = 0;
let lastWindowH = 0;

function applyWindowSizing() {
  const scaledW = Math.round(frameWidth * zoom);
  const scaledH = Math.round(frameHeight * zoom);
  frameEl.style.width = `${scaledW}px`;
  frameEl.style.height = `${scaledH}px`;
  frameEl.width = scaledW;
  frameEl.height = scaledH;
  document.body.classList.toggle("zoom-2x", zoom === 2);
  const winW = scaledW;
  const winH = scaledH + TOOLBAR_H;
  if (winW !== lastWindowW || winH !== lastWindowH) {
    lastWindowW = winW;
    lastWindowH = winH;
    void invoke("resize_turing_simulator", { width: winW, height: winH }).catch(() => {});
  }
}

prevBtn.addEventListener("click", () => void invoke("turing_simulator_step", { delta: -1 }).catch(() => {}));
nextBtn.addEventListener("click", () => void invoke("turing_simulator_step", { delta: 1 }).catch(() => {}));
zoomSelect.addEventListener("change", (event) => {
  const next = Number(event.target.value);
  zoom = [1, 1.5, 2].includes(next) ? next : 1;
  applyWindowSizing();
});

try {
  await window.__TAURI__.event.listen("quotadesk:turing-sim-frame", (event) => {
    const payload = event.payload;
    if (typeof payload?.dataUrl !== "string" || !payload.dataUrl.startsWith("data:image/png;base64,")) return;
    frameWidth = Math.max(240, Math.min(960, Number(payload.width) || 480));
    frameHeight = Math.max(240, Math.min(960, Number(payload.height) || 320));
    frameEl.src = payload.dataUrl;
    const page = Number(payload.page) || 1;
    const totalPages = Math.max(1, Number(payload.totalPages) || 1);
    infoEl.textContent = totalPages > 1
      ? `${frameWidth}×${frameHeight} · Pág ${page}/${totalPages}`
      : `${frameWidth}×${frameHeight}`;
    prevBtn.disabled = totalPages <= 1;
    nextBtn.disabled = totalPages <= 1;
    applyWindowSizing();
  });

  await invoke("turing_simulator_ready");
} catch (error) {
  infoEl.textContent = `Erro: ${error}`;
}

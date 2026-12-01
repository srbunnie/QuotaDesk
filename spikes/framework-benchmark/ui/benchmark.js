const costChart = document.getElementById("costChart");
const chartContext = costChart.getContext("2d");
chartContext.strokeStyle = "#ee7c4e";
chartContext.lineWidth = 2;
chartContext.beginPath();
chartContext.moveTo(0, 170);
for (let x = 0; x <= 600; x += 10) {
  const y = 164 - Math.abs(Math.sin(x / 39) * Math.sin(x / 17) * 140);
  chartContext.lineTo(x, y);
}
chartContext.stroke();

const width = 320;
const height = 480;
const tile = 16;
const base = new Uint16Array(width * height);
for (let y = 0; y < height; y++) {
  for (let x = 0; x < width; x++) {
    const band = y > 70 && y < 100 && x > 16 && x < 300;
    base[y * width + x] = band ? 0x4208 : 0x1082;
  }
}

let previous = new Uint16Array(base);
let frame = new Uint16Array(base);
let rgba = new Uint8ClampedArray(width * height * 4);
let timer = 0;
let tick = 0;
let dirtyTiles = 0;
const turingCanvas = document.getElementById("turingCanvas");
const turingContext = turingCanvas.getContext("2d", { alpha: false });

function frameStep() {
  frame.set(base);
  const x0 = 20 + ((tick * 5) % 270);
  const y0 = 160 + (tick % 190);
  for (let y = y0; y < y0 + 12; y++) {
    for (let x = x0; x < x0 + 12; x++) frame[y * width + x] = 0xffe0;
  }

  dirtyTiles = 0;
  for (let ty = 0; ty < height / tile; ty++) {
    for (let tx = 0; tx < width / tile; tx++) {
      let changed = false;
      for (let y = 0; y < tile && !changed; y++) {
        const start = (ty * tile + y) * width + tx * tile;
        for (let x = 0; x < tile; x++) {
          if (frame[start + x] !== previous[start + x]) { changed = true; break; }
        }
      }
      if (changed) dirtyTiles++;
    }
  }

  for (let i = 0; i < frame.length; i++) {
    const pixel = frame[i];
    const offset = i * 4;
    rgba[offset] = ((pixel >> 11) & 31) * 255 / 31;
    rgba[offset + 1] = ((pixel >> 5) & 63) * 255 / 63;
    rgba[offset + 2] = (pixel & 31) * 255 / 31;
    rgba[offset + 3] = 255;
  }
  turingContext.putImageData(new ImageData(rgba, width, height), 0, 0);
  previous.set(frame);
  tick++;
  document.getElementById("frameStats").textContent = `${dirtyTiles} tiles alterados · ${dirtyTiles * tile * tile * 2} bytes RGB565 · ${tick} quadros`;
}

function startSimulation() {
  if (timer) return;
  document.getElementById("mode").textContent = "Turing 8 Hz";
  timer = window.setInterval(frameStep, 125);
  frameStep();
}

function stopSimulation() {
  if (!timer) return;
  clearInterval(timer);
  timer = 0;
  document.getElementById("mode").textContent = "Idle";
  document.getElementById("frameStats").textContent = "Simulação desligada";
}

document.getElementById("mode").addEventListener("click", () => timer ? stopSimulation() : startSimulation());
if (new URLSearchParams(location.search).get("mode") === "turing") startSimulation();
if (window.__TAURI__?.core) {
  window.__TAURI__.core.invoke("turing_benchmark_enabled").then((enabled) => enabled && startSimulation());
}

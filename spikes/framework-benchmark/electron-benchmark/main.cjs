const path = require("node:path");
const { app, BrowserWindow, Menu, Tray } = require("electron");

let windowRef;
let trayRef;

function createWindow() {
  windowRef = new BrowserWindow({
    width: 1120,
    height: 820,
    minWidth: 760,
    minHeight: 600,
    backgroundColor: "#08090b",
    title: "QuotaDesk Framework Benchmark · Electron",
    webPreferences: {
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
    },
  });

  windowRef.loadFile(path.join(__dirname, "..", "ui", "index.html"), {
    query: { mode: process.argv.includes("--turing-sim") ? "turing" : "idle" },
  });

  windowRef.on("closed", () => { windowRef = undefined; });
}

app.whenReady().then(() => {
  createWindow();
  trayRef = new Tray(path.join(__dirname, "assets", "quotadesk.ico"));
  trayRef.setToolTip("QuotaDesk benchmark · local only");
  trayRef.setContextMenu(Menu.buildFromTemplate([
    { label: "Abrir QuotaDesk", click: () => windowRef?.show() },
    { type: "separator" },
    { label: "Sair", click: () => app.quit() },
  ]));
});

app.on("window-all-closed", (event) => event.preventDefault());
app.on("activate", () => { if (!windowRef) createWindow(); });

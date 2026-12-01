# Framework resource benchmark (local only)

This spike compares functional MVPs with equivalent static usage-dashboard-like windows in Avalonia, Tauri, and Electron. The UI is intentionally basic; visual design is deferred until the final version is approved. Each build includes a native tray icon/menu. `--turing-sim` starts the same synthetic 320×480 RGB565 render/diff loop at 8 Hz to estimate renderer CPU cost without writing to the attached COM3 display.

No provider calls, credentials, network requests, telemetry, or serial writes are part of these prototypes. The Turing simulation measures frame generation/conversion/dirty-tile comparison; it does not measure driver I/O latency or the physical screen's display response.

## Measurement method

`measure-app.ps1` launches one Release app, warms it for 20 seconds, samples its root process tree for 60 seconds every five seconds, then closes that tree. Results aggregate private bytes and working set across child processes (important for Electron and WebView2) and report machine-normalized CPU plus one-core CPU.

Run each mode three times, with the same power plan, no user interaction, and the same 1120×820 window. Results from the completed local Windows run are recorded in `results.csv` and summarized in [`report.md`](report.md). Use the benchmark directory as the working directory:

```powershell
./measure-app.ps1 -Name Avalonia -FilePath ../avalonia-compatibility/bin/Release/net10.0/AvaloniaCompatibility.exe
./measure-app.ps1 -Name Avalonia -FilePath ../avalonia-compatibility/bin/Release/net10.0/AvaloniaCompatibility.exe -ArgumentList @('--turing-sim')
./measure-app.ps1 -Name Tauri -FilePath ../../apps/desktop/src-tauri/target/release/QuotaDesk.exe
./measure-app.ps1 -Name Tauri -FilePath ../../apps/desktop/src-tauri/target/release/QuotaDesk.exe -ArgumentList @('--turing-sim')
./measure-app.ps1 -Name Electron -FilePath ./electron-benchmark/node_modules/electron/dist/electron.exe -ArgumentList @('.', '--turing-sim') -WorkingDirectory ./electron-benchmark
```

For Electron idle, run the same command without `--turing-sim`. Repeat every command three times; `results.csv` stores one row per run. Build times and installer sizes are recorded separately from runtime resource usage. The Avalonia executable uses the installed .NET runtime for this comparison; a self-contained delivery package would be larger, while its running application code is the same.

These are Windows measurements. Tauri and Electron use WebView2 on Windows; macOS/Linux use different webviews. Cross-platform final resource claims require repeated native runs on those operating systems. The Turing screen is currently confirmed as a CH340 serial device on COM3, but this benchmark intentionally never opens that port.

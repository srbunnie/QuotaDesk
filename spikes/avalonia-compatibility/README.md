# Avalonia compatibility spike

Disposable Phase 1 prototype for checking whether Avalonia can host the essential QuotaDesk desktop workflows across Windows, macOS, and Linux.

## Included

- .NET 10 and Avalonia 12.2.0 desktop window
- Settings navigation and provider connection cards
- Separate Claude subscription and Anthropic API token-billing entries
- Custom-drawn usage bar
- System tray icon and native menu
- Demo content only; no QuotaDesk provider, database, credentials, telemetry, or network code

## Local validation

With a .NET 10 SDK installed and the Avalonia templates restored:

```powershell
dotnet build .\spikes\avalonia-compatibility\AvaloniaCompatibility.csproj -c Release
dotnet publish .\spikes\avalonia-compatibility\AvaloniaCompatibility.csproj -c Release -r linux-x64 --self-contained false
dotnet publish .\spikes\avalonia-compatibility\AvaloniaCompatibility.csproj -c Release -r osx-arm64 --self-contained false
```

Cross-target builds only confirm compilation and runtime-asset resolution. They do not validate launching on macOS/Linux, desktop-environment integration, tray visibility, scaling, or OS credential stores. Those require native systems or VMs.

Do not add this project to the production solution or treat the prototype as a selected architecture until the Phase 1 review is complete.

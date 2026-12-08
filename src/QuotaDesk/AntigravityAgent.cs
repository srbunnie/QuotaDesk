using System.Diagnostics;
using System.Net.Http;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace AIUsageMonitor;

/// <summary>Read-only adapter for the installed Antigravity loopback language server.
/// No OAuth files, prompts, browser scraping or account credentials are used.</summary>
internal sealed class AntigravityAgent : IAgentSource
{
    public string Id => "antigravity";
    public event Action? Changed;
    // Loopback replies are small; cap them so whatever holds the port cannot make us buffer gigabytes.
    private readonly HttpClient _http = new() { Timeout = TimeSpan.FromSeconds(5), MaxResponseContentBufferSize = 4 * 1024 * 1024 };
    private readonly CancellationTokenSource _stop = new();
    private readonly SemaphoreSlim _gate = new(1, 1);
    private readonly object _sync = new();
    private ProviderSnapshot _quota = ProviderSnapshot.Unavailable("Antigravity", L.T("Abra o Antigravity para consultar a cota.", "Open Antigravity to read the limit."));
    private ActivityState _state = ActivityState.Unknown;
    private string _detail = L.T("Antigravity fechado ou sem sinal local.", "Antigravity closed or no local signal.");
    private DateTimeOffset _lastQuota;
    private DateTimeOffset _lastCliAttempt;
    private bool _usingCli;
    private int _port, _pid;
    private string? _csrf; // Ephemeral loopback session token, never persisted or logged.
    private bool _tokenProtected;
    // Candidate PIDs of the last discovery that found nothing, and when: avoids re-running PowerShell every few seconds.
    private string _failedCandidates = "";
    private DateTimeOffset _failedAt;
    private bool _foreground;
    private static string CachePath => Path.Combine(AppPaths.DataDirectory, "antigravity-limits.json");

    public AntigravityAgent()
    {
        try
        {
            if (File.Exists(CachePath) && JsonSerializer.Deserialize<ProviderSnapshot>(File.ReadAllText(CachePath)) is { Name: "Antigravity", UpdatedAt: not null, Windows: { Count: > 0 } } cached &&
                cached.Windows.All(w => !string.IsNullOrWhiteSpace(w.Label) && double.IsFinite(w.UsedPercent) && w.UsedPercent is >= 0 and <= 100))
                _quota = cached with { Stale = true, Note = L.T("Última leitura salva; aguardando o Antigravity atualizar.", "Last saved reading; waiting for Antigravity to update.") };
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { }
        _ = PollAsync();
    }
    public void SetForeground(bool visible) => _foreground = visible;
    public AgentStatus GetStatus(DateTimeOffset now)
    {
        // The card, dock and tray see only the chosen group, so its 5-hour and weekly windows behave like Claude's.
        lock (_sync) return new(Id, "Antigravity", _state, false, _detail,
            L.T("Servidor local do Antigravity", "Antigravity local server"), _quota with { Windows = ModelChoice.Narrow(_quota.Windows) });
    }

    private async Task PollAsync()
    {
        try
        {
            while (!_stop.IsCancellationRequested)
            {
                await RefreshQuotaAsync(false);
                // Slower while Antigravity is closed: there is nothing to read, only its start to notice.
                await Task.Delay(_port == 0 ? (_foreground ? 8000 : 30000) : (_foreground ? 3000 : 10000), _stop.Token);
            }
        }
        catch (OperationCanceledException) { }
    }

    public async Task RefreshQuotaAsync(bool force)
    {
        if (!await _gate.WaitAsync(0)) return;
        try
        {
            if (_port == 0 || !Alive()) await DiscoverAsync();
            if (_port == 0)
            {
                if (!force && DateTimeOffset.UtcNow - _lastCliAttempt < TimeSpan.FromMinutes(1) && _usingCli)
                    return;
                _usingCli = false;
                if (force || DateTimeOffset.UtcNow - _lastCliAttempt >= TimeSpan.FromMinutes(1))
                {
                    _lastCliAttempt = DateTimeOffset.UtcNow;
                    var cliWindows = await ReadCliQuotaAsync();
                    if (cliWindows.Count > 0)
                    {
                        FollowActiveGroup(cliWindows);
                        lock (_sync)
                        {
                            _quota = new("Antigravity", cliWindows, DateTimeOffset.Now,
                                Source: L.T("Antigravity · CLI oficial", "Antigravity · official CLI"), Note: GroupsSummary(cliWindows));
                            _state = ActivityState.Unknown;
                            _detail = L.T("Cota da CLI; atividade sem sinal local.", "CLI limits available; no local activity signal.");
                        }
                        _usingCli = true;
                        SaveCache();
                        return;
                    }
                }
                if (_tokenProtected)
                {
                    throw new IOException(L.T(
                        "Antigravity aberto com token protegido (2.36+), sem arquivo de descoberta local em ~/.gemini/antigravity/daemon. Reinicie o Antigravity ou consulte a cota nas Configurações dele ou com /usage no agy.",
                        "Antigravity is open with a protected token (2.36+) and no local discovery file under ~/.gemini/antigravity/daemon. Restart Antigravity or check quota in its Settings or via /usage in agy."));
                }
                throw new IOException(L.T("Antigravity fechado. Abra o aplicativo para atualizar a cota.", "Antigravity closed. Open the app to update the limit."));
            }
            if (_usingCli) _lastQuota = default;
            _usingCli = false;
            if (force || DateTimeOffset.UtcNow - _lastQuota >= TimeSpan.FromSeconds(30))
            {
                // Groups with separate 5-hour and weekly windows (the Settings screen). Older versions only report
                // one fraction per model, so that stays as the fallback.
                var windows = new List<LimitWindow>();
                try { using var summary = await ReadAsync("RetrieveUserQuotaSummary"); windows = ParseQuotaSummary(summary.RootElement); }
                catch (Exception ex) when (ex is HttpRequestException or JsonException) { }
                var grouped = windows.Count > 0;
                if (!grouped) { using var data = await ReadAsync("GetUserStatus"); windows = ParseQuota(data.RootElement); }
                if (windows.Count == 0) throw new IOException(L.T("O servidor local ainda não informou cotas.", "The local server has not reported limits yet."));
                if (grouped) FollowActiveGroup(windows);
                lock (_sync) _quota = new("Antigravity", windows, DateTimeOffset.Now,
                    Source: L.T("Antigravity · servidor local", "Antigravity · local server"), Note: grouped
                        ? L.T("Cota por grupo de modelos; não representa o chat Gemini. ", "Limit per model group; not the Gemini chat. ") + GroupsSummary(windows)
                        : L.T("Cota por modelo (rodinha do mouse para trocar); não representa o chat Gemini.", "Limit per model (mouse wheel to switch); not the Gemini chat."));
                _lastQuota = DateTimeOffset.UtcNow;
                SaveCache();
            }
            // Activity is independent of quota changes. Only explicit server states activate the character.
            try
            {
                using var data = await ReadHubActivityAsync();
                var state = ParseActivity(data.RootElement);
                lock (_sync) { _state = state; _detail = state == ActivityState.Working ? L.T("Execução ativa informada pelo Antigravity.", "Antigravity reports an active run.")
                    : state == ActivityState.Idle ? L.T("Nenhuma execução ativa informada pelo Antigravity.", "Antigravity reports no active run.")
                    : L.T("Atividade não informada por esta versão do Antigravity.", "This Antigravity version does not report activity."); }
            }
            catch (Exception ex) when (ex is HttpRequestException or JsonException or IOException or TaskCanceledException)
            { lock (_sync) { _state = ActivityState.Unknown; _detail = L.T("Cota disponível; atividade sem sinal local.", "Limit available; no local activity signal."); } }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or HttpRequestException or JsonException or TaskCanceledException or InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            _port = 0; _csrf = null;
            lock (_sync)
            {
                _state = ActivityState.Unknown;
                _detail = _tokenProtected
                    ? L.T("Antigravity aberto; esta versão não compartilha a cota.", "Antigravity open; this version does not expose the limit.")
                    : L.T("Antigravity fechado ou sem sinal local.", "Antigravity closed or no local signal.");
                _quota = _quota with { Stale = _quota.Windows.Count > 0, Error = ex is IOException ? ex.Message : L.T("Não foi possível consultar o servidor local do Antigravity.", "Could not reach the Antigravity local server.") };
            }
        }
        finally { _gate.Release(); Changed?.Invoke(); }
    }

    /// <summary>"Gemini 37% · Claude e GPT 0%": every group's usage in one line, so the hidden group is not a mystery.</summary>
    private static string GroupsSummary(IReadOnlyList<LimitWindow> windows) =>
        string.Join(" · ", windows.Where(w => w.Group is not null).GroupBy(w => w.Group!).Select(g => $"{g.Key} {g.Max(w => w.UsedRounded)}%"));

    /// <summary>Switches the card to the group whose usage went up since the last reading (the one being used).</summary>
    private void FollowActiveGroup(List<LimitWindow> current)
    {
        List<LimitWindow> before;
        lock (_sync) before = [.. _quota.Windows];
        var grew = current.Where(w => w.Group is not null && before.FirstOrDefault(b => b.Group == w.Group && b.Kind == w.Kind) is { } old &&
                                      w.UsedPercent > old.UsedPercent + 0.05)
            .OrderByDescending(w => w.UsedPercent).FirstOrDefault();
        if (grew?.Group is { } group) ModelChoice.Follow(group);
    }

    private bool Alive()
    {
        // A reused PID must still be a language server, not whatever process got the number afterwards.
        try { using var process = Process.GetProcessById(_pid); return !process.HasExited && IsServerName(process.ProcessName); }
        catch (ArgumentException) { return false; }
    }

    // Older builds run language_server*.exe; the current Antigravity IDE runs the same server as agy.exe (~/.gemini/bin) with --hub.
    private static bool IsServerName(string name) =>
        name.StartsWith("language_server", StringComparison.OrdinalIgnoreCase) || name.Equals("agy", StringComparison.OrdinalIgnoreCase);

    private static bool IsAntigravityServerPath(string path)
    {
        var programs = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs") + Path.DirectorySeparatorChar;
        var gemini = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".gemini", "bin") + Path.DirectorySeparatorChar;
        return (path.StartsWith(programs, StringComparison.OrdinalIgnoreCase) && path.Contains("antigravity", StringComparison.OrdinalIgnoreCase)) ||
               path.StartsWith(gemini, StringComparison.OrdinalIgnoreCase);
    }

    private void SaveCache()
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(CachePath)!);
            ProviderSnapshot quota;
            lock (_sync) quota = _quota;
            // Only normalized percentages, labels and renewal times; no raw account response or session token.
            File.WriteAllText(CachePath + ".tmp", JsonSerializer.Serialize(quota));
            File.Move(CachePath + ".tmp", CachePath, true);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    private const int MaxHubFileBytes = 16 * 1024;

    internal static bool IsDiscoveryFilename(string name) =>
        (name.StartsWith("hub_", StringComparison.OrdinalIgnoreCase) || name.StartsWith("ls_", StringComparison.OrdinalIgnoreCase)) &&
        name.EndsWith(".json", StringComparison.OrdinalIgnoreCase);

    private static string? HubDirectory()
    {
        var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        return string.IsNullOrWhiteSpace(home) ? null : Path.Combine(home, ".gemini", "antigravity", "daemon");
    }

    internal static (string Csrf, int Port)? ParseHubFile(ReadOnlySpan<byte> bytes, int pid, int[] listening)
    {
        try
        {
            using var doc = JsonDocument.Parse(bytes.ToArray());
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) return null;
            if (!root.TryGetProperty("pid", out var pidProp) || !pidProp.TryGetInt32(out var filePid) || filePid != pid) return null;
            if (!root.TryGetProperty("httpPort", out var portProp) || !portProp.TryGetInt32(out var httpPort) || httpPort is <= 0 or > 65535) return null;
            if (listening.Length > 0 && !listening.Contains(httpPort)) return null;
            if (!root.TryGetProperty("csrfToken", out var tokenProp) || tokenProp.ValueKind != JsonValueKind.String) return null;
            var csrf = tokenProp.GetString() ?? "";
            if (csrf.Length == 0 || csrf.Length > 256) return null;
            return (csrf, httpPort);
        }
        catch (JsonException) { return null; }
    }

    /// <summary>Reads ~/.gemini/antigravity/daemon/{hub,ls}_*.json written by Antigravity 2.34+/2.36+ only when PID and listening port match.</summary>
    private static (string Csrf, int Port)? ReadHubDiscovery(int pid, int[] listening)
    {
        var dir = HubDirectory();
        if (dir is null || !Directory.Exists(dir)) return null;
        try
        {
            foreach (var file in Directory.EnumerateFiles(dir))
            {
                if (!IsDiscoveryFilename(Path.GetFileName(file))) continue;
                var info = new FileInfo(file);
                if (!info.Exists || info.Length > MaxHubFileBytes) continue;
                byte[] bytes;
                try { bytes = File.ReadAllBytes(file); }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { continue; }
                try
                {
                    if (ParseHubFile(bytes, pid, listening) is { } found) return found;
                }
                finally { Array.Clear(bytes); }
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        return null;
    }

    private async Task DiscoverAsync()
    {
        _port = 0; _csrf = null; _tokenProtected = false;
        // Antigravity closed is the common case: a cheap process-list check avoids starting PowerShell every few seconds.
        // The binary is language_server.exe in older builds and language_server_windows_x64.exe in "Antigravity IDE".
        // Windsurf/Codeium ship a language_server too: skip processes whose path is clearly not Antigravity's.
        var running = Process.GetProcesses().Where(p => IsServerName(p.ProcessName)).ToArray();
        var candidates = new List<int>();
        foreach (var candidate in running)
        {
            using (candidate)
            {
                string? path = null;
                try { path = candidate.MainModule?.FileName; }
                catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException) { }
                if (path is null || IsAntigravityServerPath(path)) candidates.Add(candidate.Id);
            }
        }
        if (candidates.Count == 0) return;
        // The same processes that yielded nothing a moment ago will not answer differently: retry soon after launch.
        var key = string.Join(",", candidates.Order());
        if (key == _failedCandidates && DateTimeOffset.UtcNow - _failedAt < TimeSpan.FromSeconds(15)) return;
        _failedCandidates = key;
        _failedAt = DateTimeOffset.UtcNow;
        // WMI supplies either the command-line --csrf_token or the live PID/ports to match against ~/.gemini/antigravity/daemon/*.json.
        var shell = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
        var start = new ProcessStartInfo(shell) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true };
        start.ArgumentList.Add("-NoProfile"); start.ArgumentList.Add("-NonInteractive"); start.ArgumentList.Add("-Command");
        start.ArgumentList.Add("Get-CimInstance Win32_Process -Filter \"name like 'language_server%' or name = 'agy.exe'\" | ForEach-Object { [pscustomobject]@{ ProcessId = $_.ProcessId; ExecutablePath = $_.ExecutablePath; CommandLine = $_.CommandLine; Ports = @(Get-NetTCPConnection -State Listen -OwningProcess $_.ProcessId -ErrorAction SilentlyContinue | ForEach-Object { $_.LocalPort }) } } | ConvertTo-Json -Compress");
        using var process = Process.Start(start) ?? throw new IOException(L.T("Servidor local indisponível.", "Local server unavailable."));
        var outputTask = process.StandardOutput.ReadToEndAsync(_stop.Token);
        var errorTask = process.StandardError.ReadToEndAsync(_stop.Token);
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(_stop.Token);
        timeout.CancelAfter(TimeSpan.FromSeconds(10));
        try { await process.WaitForExitAsync(timeout.Token); }
        catch { try { process.Kill(); } catch (InvalidOperationException) { } throw; }
        var output = await outputTask; await errorTask;
        if (string.IsNullOrWhiteSpace(output)) return;
        using var json = JsonDocument.Parse(output);
        var entries = json.RootElement.ValueKind == JsonValueKind.Array ? json.RootElement.EnumerateArray().ToArray() : [json.RootElement];
        var sawProtectedWithoutHub = false;
        foreach (var entry in entries)
        {
            // Only Antigravity's own server, installed per user (Programs\...antigravity... or ~/.gemini/bin/agy.exe).
            if (!entry.TryGetProperty("ExecutablePath", out var exe) || exe.ValueKind != JsonValueKind.String ||
                exe.GetString() is not { } path || !IsAntigravityServerPath(path)) continue;
            if (!entry.TryGetProperty("ProcessId", out var pidProp) || !pidProp.TryGetInt32(out var pid)) continue;
            var command = entry.TryGetProperty("CommandLine", out var cl) && cl.ValueKind == JsonValueKind.String ? cl.GetString() ?? "" : "";
            var list = entry.TryGetProperty("Ports", out var ports)
                ? (ports.ValueKind == JsonValueKind.Array
                    ? ports.EnumerateArray().Where(p => p.ValueKind == JsonValueKind.Number && p.TryGetInt32(out _)).Select(p => p.GetInt32()).ToArray()
                    : ports.ValueKind == JsonValueKind.Number ? [ports.GetInt32()] : Array.Empty<int>())
                : Array.Empty<int>();
            var token = Regex.Match(command, "--csrf_token(?:=|\\s+)\"?([^\\s\"]+)");
            if (token.Success)
            {
                foreach (var port in list)
                {
                    if (port is < 1 or > 65535 || !await ProbeAsync(port, token.Groups[1].Value)) continue;
                    _pid = pid; _port = port; _csrf = token.Groups[1].Value; _tokenProtected = false;
                    _failedCandidates = "";
                    return;
                }
                continue;
            }
            // Antigravity 2.34+/2.36+: --read_host_bridge_token_from_stdin or `agy.exe --hub` writes the port and token to ~/.gemini/antigravity/daemon/*.json.
            var hasStdin = command.Contains("--read_host_bridge_token_from_stdin", StringComparison.OrdinalIgnoreCase);
            var hasHub = Regex.IsMatch(command, @"(?:^|\s)--hub(?:=|\s|$)", RegexOptions.IgnoreCase);
            if (!hasStdin && !hasHub && list.Length == 0) continue;
            if (ReadHubDiscovery(pid, list) is { } hub && await ProbeAsync(hub.Port, hub.Csrf))
            {
                _pid = pid; _port = hub.Port; _csrf = hub.Csrf; _tokenProtected = false;
                _failedCandidates = "";
                return;
            }
            if (hasStdin) sawProtectedWithoutHub = true;
        }
        _tokenProtected = sawProtectedWithoutHub;
    }

    /// <summary>The server listens on several ports (HTTPS gRPC, extension server, plain HTTP): keep the one that answers.</summary>
    private async Task<bool> ProbeAsync(int port, string csrf)
    {
        try
        {
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(_stop.Token);
            timeout.CancelAfter(TimeSpan.FromSeconds(3));
            using var request = new HttpRequestMessage(HttpMethod.Post, $"http://127.0.0.1:{port}/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary");
            request.Headers.Add("X-Codeium-Csrf-Token", csrf);
            request.Content = new StringContent("{}", System.Text.Encoding.UTF8, "application/json");
            using var response = await _http.SendAsync(request, timeout.Token);
            // Older versions lack this method (404) but still answer GetUserStatus on the same port.
            return response.IsSuccessStatusCode || response.StatusCode == System.Net.HttpStatusCode.NotFound;
        }
        catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException or IOException) { return false; }
    }

    private async Task<JsonDocument> ReadAsync(string method)
    {
        using var request = new HttpRequestMessage(HttpMethod.Post, $"http://127.0.0.1:{_port}/exa.language_server_pb.LanguageServerService/{method}");
        request.Headers.Add("X-Codeium-Csrf-Token", _csrf);
        request.Content = new StringContent("{}", System.Text.Encoding.UTF8, "application/json");
        using var response = await _http.SendAsync(request, _stop.Token);
        response.EnsureSuccessStatusCode();
        return JsonDocument.Parse(await response.Content.ReadAsStringAsync(_stop.Token));
    }

    private async Task<JsonDocument> ReadHubActivityAsync()
    {
        // The 2.18 Hub uses Connect streaming; its initial frame is the current summary snapshot.
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(_stop.Token);
        timeout.CancelAfter(TimeSpan.FromSeconds(5));
        using var request = new HttpRequestMessage(HttpMethod.Post, $"http://127.0.0.1:{_port}/exa.language_server_pb.LanguageServerService/JetboxSubscribeToSummaries");
        request.Headers.Add("X-Codeium-Csrf-Token", _csrf);
        request.Headers.Add("Connect-Protocol-Version", "1");
        request.Content = new ByteArrayContent([0, 0, 0, 0, 2, 123, 125]);
        request.Content.Headers.ContentType = new("application/connect+json");
        using var response = await _http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, timeout.Token);
        if (response.StatusCode == System.Net.HttpStatusCode.NotFound) return await ReadAsync("GetAllCascadeTrajectories");
        response.EnsureSuccessStatusCode();
        using var stream = await response.Content.ReadAsStreamAsync(timeout.Token);
        var header = new byte[5];
        await stream.ReadExactlyAsync(header, timeout.Token);
        var size = System.Buffers.Binary.BinaryPrimitives.ReadUInt32BigEndian(header.AsSpan(1));
        if (header[0] != 0 || size > 1024 * 1024) throw new HttpRequestException("Unsupported local state frame.");
        var body = new byte[size];
        await stream.ReadExactlyAsync(body, timeout.Token);
        return JsonDocument.Parse(body);
    }

    internal static List<LimitWindow> ParseQuota(JsonElement root)
    {
        var windows = new List<LimitWindow>();
        if (root.ValueKind != JsonValueKind.Object || !root.TryGetProperty("userStatus", out var status) || status.ValueKind != JsonValueKind.Object || !status.TryGetProperty("cascadeModelConfigData", out var config) || config.ValueKind != JsonValueKind.Object ||
            !config.TryGetProperty("clientModelConfigs", out var models) || models.ValueKind != JsonValueKind.Array) return windows;
        foreach (var model in models.EnumerateArray())
        {
            if (model.ValueKind != JsonValueKind.Object || !model.TryGetProperty("label", out var label) || label.ValueKind != JsonValueKind.String ||
                !model.TryGetProperty("quotaInfo", out var quota) || quota.ValueKind != JsonValueKind.Object || !quota.TryGetProperty("remainingFraction", out var fraction) ||
                fraction.ValueKind != JsonValueKind.Number || !fraction.TryGetDouble(out var remaining) || !double.IsFinite(remaining) || remaining is < 0 or > 1) continue;
            DateTimeOffset? reset = quota.TryGetProperty("resetTime", out var time) ? LimitParsing.Epoch(time) : null;
            windows.Add(new(label.GetString()!, (1 - remaining) * 100, reset));
        }
        return windows.OrderByDescending(w => w.Label.StartsWith("Gemini", StringComparison.OrdinalIgnoreCase)).ThenBy(w => w.Label, StringComparer.Ordinal).ToList();
    }

    private async Task<List<LimitWindow>> ReadCliQuotaAsync()
    {
        var profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        if (string.IsNullOrWhiteSpace(profile)) return [];
        var executable = Path.Combine(profile, ".gemini", "bin", "agy.exe");
        if (!File.Exists(executable)) return [];

        var start = new ProcessStartInfo(executable)
        {
            UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = profile,
            RedirectStandardOutput = true, RedirectStandardError = true, RedirectStandardInput = true
        };
        start.ArgumentList.Add("usage");
        start.ArgumentList.Add("--json");
        using var process = Process.Start(start);
        if (process is null) return [];
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(_stop.Token);
        deadline.CancelAfter(TimeSpan.FromSeconds(10));
        var token = deadline.Token;
        var stderr = process.StandardError.BaseStream.CopyToAsync(Stream.Null, token);
        byte[] bytes = new byte[256 * 1024 + 1];
        try
        {
            process.StandardInput.Close();
            int length = await process.StandardOutput.BaseStream.ReadAtLeastAsync(bytes, bytes.Length, false, token);
            if (length == bytes.Length) return [];
            await process.WaitForExitAsync(token);
            await stderr;
            if (process.ExitCode != 0) return [];
            using var document = JsonDocument.Parse(bytes.AsMemory(0, length));
            return ParseCliQuota(document.RootElement);
        }
        catch (OperationCanceledException) { return []; }
        finally
        {
            if (!process.HasExited)
            {
                try { process.Kill(entireProcessTree: true); } catch (InvalidOperationException) { }
            }
            deadline.Cancel();
            try { await stderr; } catch (OperationCanceledException) { }
            Array.Clear(bytes);
        }
    }

    internal static List<LimitWindow> ParseCliQuota(JsonElement root) =>
        root.ValueKind == JsonValueKind.Object && root.TryGetProperty("command", out var command) &&
        command.ValueKind == JsonValueKind.Object && command.TryGetProperty("data", out var data)
            ? ParseGroups(data, cli: true)
            : [];

    internal static List<LimitWindow> ParseQuotaSummary(JsonElement root) =>
        root.ValueKind == JsonValueKind.Object && root.TryGetProperty("response", out var response)
            ? ParseGroups(response, cli: false)
            : [];

    private static List<LimitWindow> ParseGroups(JsonElement root, bool cli)
    {
        var windows = new List<LimitWindow>();
        if (root.ValueKind != JsonValueKind.Object ||
            !root.TryGetProperty("groups", out var groups) || groups.ValueKind != JsonValueKind.Array) return windows;
        foreach (var group in groups.EnumerateArray())
        {
            if (group.ValueKind != JsonValueKind.Object || !group.TryGetProperty(cli ? "name" : "displayName", out var name) || name.ValueKind != JsonValueKind.String ||
                !group.TryGetProperty("buckets", out var buckets) || buckets.ValueKind != JsonValueKind.Array) continue;
            var groupName = GroupName(name.GetString()!);
            foreach (var bucket in buckets.EnumerateArray())
            {
                // Buckets measured as an amount instead of a fraction are skipped rather than guessed.
                if (bucket.ValueKind != JsonValueKind.Object || !bucket.TryGetProperty(cli ? "remaining_fraction" : "remainingFraction", out var fraction) ||
                    fraction.ValueKind != JsonValueKind.Number || !fraction.TryGetDouble(out var remaining) || !double.IsFinite(remaining) || remaining is < 0 or > 1) continue;
                var window = bucket.TryGetProperty("window", out var w) && w.ValueKind == JsonValueKind.String ? w.GetString() : null;
                var kind = window switch { "5h" => WindowKind.FiveHour, "weekly" => WindowKind.Weekly, _ => WindowKind.Other };
                if (cli && kind == WindowKind.Other) continue;
                var label = kind switch
                {
                    WindowKind.FiveHour => L.T("5 horas", "5 hours"), WindowKind.Weekly => L.T("Semanal", "Weekly"),
                    _ => bucket.TryGetProperty("displayName", out var d) && d.ValueKind == JsonValueKind.String ? d.GetString()! : window ?? L.T("Limite", "Limit")
                };
                DateTimeOffset? reset = bucket.TryGetProperty(cli ? "reset_time" : "resetTime", out var time) ? LimitParsing.Epoch(time) : null;
                windows.Add(new LimitWindow(label, (1 - remaining) * 100, reset, kind) { Group = groupName });
            }
        }
        return windows;
    }

    /// <summary>"Gemini Models" → "Gemini", "Claude and GPT models" → "Claude e GPT"; unknown names pass through.</summary>
    private static string GroupName(string name) =>
        Regex.Replace(Regex.Replace(name.Trim(), @"\s+models$", "", RegexOptions.IgnoreCase), @"\band\b", L.T("e", "and"));

    internal static ActivityState ParseActivity(JsonElement root)
    {
        if (root.ValueKind != JsonValueKind.Object) return ActivityState.Unknown;
        if (!root.TryGetProperty("updates", out var summaries) && !root.TryGetProperty("trajectorySummaries", out summaries) && !root.TryGetProperty("summaries", out summaries)) return root.EnumerateObject().Any() ? ActivityState.Unknown : ActivityState.Idle;
        if (summaries.ValueKind != JsonValueKind.Object) return ActivityState.Unknown;
        var unknown = false;
        var waiting = false;
        foreach (var item in summaries.EnumerateObject())
        {
            if (item.Value.ValueKind != JsonValueKind.Object) { unknown = true; continue; }
            if (item.Value.TryGetProperty("waitingSteps", out var steps) && steps.ValueKind == JsonValueKind.Array && steps.GetArrayLength() > 0)
            { waiting = true; continue; }
            if (!item.Value.TryGetProperty("status", out var status))
            {
                if (item.Value.TryGetProperty("notFullyIdle", out var active) && active.ValueKind == JsonValueKind.False) continue;
                unknown = true; continue;
            }
            var value = status.ValueKind == JsonValueKind.String ? status.GetString() : status.ToString();
            if (value is "RUNNING" or "BUSY" or "CANCELING" or "2" or "3" or "4" ||
                value is "CASCADE_RUN_STATUS_RUNNING" or "CASCADE_RUN_STATUS_BUSY" or "CASCADE_RUN_STATUS_CANCELING" or "CASCADE_STATUS_RUNNING") return ActivityState.Working;
            if (value is not ("IDLE" or "1" or "CASCADE_RUN_STATUS_IDLE" or "CASCADE_STATUS_IDLE" or "CASCADE_STATUS_DONE" or "CASCADE_STATUS_CANCELED")) unknown = true;
        }
        return waiting ? ActivityState.Waiting : unknown ? ActivityState.Unknown : ActivityState.Idle;
    }

    public void Dispose() { _stop.Cancel(); }
}

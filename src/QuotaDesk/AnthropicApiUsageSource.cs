using System.Globalization;
using System.Net;
using System.Text.Json;

namespace AIUsageMonitor;

/// <summary>Reads Anthropic's documented Analytics API only. It never sends model prompts or stores raw responses.</summary>
internal sealed class AnthropicApiUsageSource : IUsageSource
{
    private const string BaseAddress = "https://api.anthropic.com/v1/organizations/analytics/";
    private const string Beta = "analytics-usage-cost-2026-08-24";
    private const string Version = "2026-10-21";
    private static readonly DateTimeOffset Earliest = new(2026, 1, 1, 0, 0, 0, TimeSpan.Zero);
    private readonly UsageCredentialStore _credentials;
    private readonly HttpClient _http;
    private readonly bool _ownsClient;
    private readonly SemaphoreSlim _gate = new(1, 1);

    public AnthropicApiUsageSource(UsageConnection connection, UsageCredentialStore credentials, HttpClient? http = null)
    {
        Connection = connection;
        _credentials = credentials;
        _http = http ?? new HttpClient(new SocketsHttpHandler { AllowAutoRedirect = false }) { Timeout = TimeSpan.FromSeconds(25) };
        _ownsClient = http is null;
    }

    public UsageConnection Connection { get; }
    public UsageCapabilities Capabilities => UsageProviderCatalog.FindConnection("claude", "api")!.Capabilities;

    public async Task<UsageConnectionStatus> VerifyAsync(CancellationToken cancellationToken)
    {
        if (_credentials.Get(Connection.Id) is not { Length: > 0 } key)
            return new(false, DateTimeOffset.UtcNow, L.T("Chave Admin/Analytics não configurada.", "Admin/Analytics key is not configured."));
        try
        {
            var today = DateTimeOffset.UtcNow.Date;
            var from = Max(Earliest, today.AddDays(-1));
            if (from >= today) from = today.AddDays(-1);
            await FetchRowsAsync("usage", from, today, key, cancellationToken).ConfigureAwait(false);
            return new(true, DateTimeOffset.UtcNow, L.T("Analytics API acessível; dados podem ter até 24 h de atraso.", "Analytics API reachable; data may be delayed by up to 24 hours."));
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { throw; }
        catch (Exception ex) when (IsExpected(ex))
        {
            return new(false, DateTimeOffset.UtcNow, SafeError(ex));
        }
    }

    public async Task<IReadOnlyList<UsageRecord>> ReadUsageAsync(DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken)
    {
        var key = _credentials.Get(Connection.Id);
        if (string.IsNullOrEmpty(key)) throw new InvalidOperationException(L.T("Chave Admin/Analytics não configurada.", "Admin/Analytics key is not configured."));
        var start = Max(Max(Earliest, new DateTimeOffset(DateTime.UtcNow.AddDays(-365).Date, TimeSpan.Zero)), new DateTimeOffset(from.UtcDateTime.Date, TimeSpan.Zero));
        var end = new DateTimeOffset(to.UtcDateTime.Date, TimeSpan.Zero);
        if (end <= start) return [];

        await _gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            var combined = new Dictionary<string, UsageRecord>(StringComparer.Ordinal);
            for (var chunkStart = start; chunkStart < end;)
            {
                cancellationToken.ThrowIfCancellationRequested();
                var chunkEnd = chunkStart.AddDays(31) < end ? chunkStart.AddDays(31) : end;
                var usageRows = await FetchRowsAsync("usage", chunkStart, chunkEnd, key, cancellationToken).ConfigureAwait(false);
                foreach (var row in usageRows)
                {
                    var record = ParseUsageRecord(row, Connection.Id);
                    if (record is not null) combined[record.SourceKey] = record;
                }
                var costRows = await FetchRowsAsync("cost", chunkStart, chunkEnd, key, cancellationToken).ConfigureAwait(false);
                foreach (var row in costRows)
                {
                    var cost = ParseCost(row, Connection.Id);
                    if (cost is null) continue;
                    combined[cost.SourceKey] = combined.TryGetValue(cost.SourceKey, out var previous)
                        ? previous with { Amount = cost.Amount, Currency = "USD", CostKind = UsageCostKind.ProviderReported }
                        : cost;
                }
                chunkStart = chunkEnd;
            }
            return combined.Values.OrderBy(x => x.At).ThenBy(x => x.ModelId, StringComparer.Ordinal).ToArray();
        }
        finally { _gate.Release(); }
    }

    public Task<UsageLimitSnapshot> ReadLimitsAsync(CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult(new UsageLimitSnapshot(Connection.Id, Connection.ProviderId,
            Connection.AccountLabel ?? Connection.DisplayName, [], null, true,
            L.T("Analytics API não fornece limites de assinatura.", "Analytics API does not provide subscription limits.")));
    }

    private async Task<List<JsonElement>> FetchRowsAsync(string endpoint, DateTimeOffset from, DateTimeOffset to,
        string key, CancellationToken cancellationToken)
    {
        var rows = new List<JsonElement>();
        string? page = null;
        for (var pageNumber = 0; pageNumber < 100; pageNumber++)
        {
            var query = $"starting_at={Encode(from)}&ending_at={Encode(to)}&time_bucket_width=1d&group_by%5B%5D=model&order_by=time&order=asc&limit=1000";
            if (!string.IsNullOrWhiteSpace(Connection.WorkspaceId))
                query += "&workspace_ids%5B%5D=" + Uri.EscapeDataString(Connection.WorkspaceId);
            if (page is not null) query += "&page=" + Uri.EscapeDataString(page);
            using var request = new HttpRequestMessage(HttpMethod.Get, BaseAddress + endpoint + "?" + query);
            request.Headers.TryAddWithoutValidation("x-api-key", key);
            request.Headers.TryAddWithoutValidation("anthropic-version", Version);
            request.Headers.TryAddWithoutValidation("anthropic-beta", Beta);
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
            timeout.CancelAfter(TimeSpan.FromSeconds(25));
            using var response = await _http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, timeout.Token).ConfigureAwait(false);
            if (response.RequestMessage?.RequestUri is { } finalUri &&
                (!string.Equals(finalUri.Host, "api.anthropic.com", StringComparison.OrdinalIgnoreCase) || finalUri.Scheme != Uri.UriSchemeHttps))
                throw new HttpRequestException("Analytics API returned an unexpected request destination.");
            if (!response.IsSuccessStatusCode) throw new HttpRequestException("Analytics API returned HTTP " + (int)response.StatusCode, null, response.StatusCode);
            await using var stream = await response.Content.ReadAsStreamAsync(timeout.Token).ConfigureAwait(false);
            using var document = await JsonDocument.ParseAsync(stream, cancellationToken: timeout.Token).ConfigureAwait(false);
            if (document.RootElement.TryGetProperty("data", out var data) && data.ValueKind == JsonValueKind.Array)
                rows.AddRange(data.EnumerateArray().Select(x => x.Clone()));
            var hasMore = document.RootElement.TryGetProperty("has_more", out var more) && more.ValueKind == JsonValueKind.True;
            page = document.RootElement.TryGetProperty("next_page", out var next) && next.ValueKind == JsonValueKind.String ? next.GetString() : null;
            if (!hasMore) return rows;
            if (string.IsNullOrWhiteSpace(page)) throw new InvalidDataException("Analytics API omitted its next-page cursor.");
        }
        throw new InvalidDataException("Analytics API exceeded the local page safety limit.");
    }

    internal static UsageRecord? ParseUsageRecord(JsonElement row, string connectionId)
    {
        if (!row.TryGetProperty("starting_at", out var startValue) || !DateTimeOffset.TryParse(startValue.GetString(), CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out var at) ||
            !row.TryGetProperty("group", out var group) || !row.TryGetProperty("usage", out var usage)) return null;
        var model = group.TryGetProperty("model", out var modelValue) && modelValue.ValueKind == JsonValueKind.String ? modelValue.GetString() : null;
        var input = Long(usage, "uncached_input_tokens");
        long writes = 0;
        if (usage.TryGetProperty("cache_creation", out var cache) && cache.ValueKind == JsonValueKind.Object)
        {
            writes += Long(cache, "ephemeral_5m_input_tokens");
            writes += Long(cache, "ephemeral_1h_input_tokens");
        }
        var read = Long(usage, "cache_read_input_tokens");
        var output = Long(usage, "output_tokens");
        var key = SourceKey(at, model);
        return new UsageRecord(key, connectionId, "claude", at, model, input, output, read, writes,
            CostKind: UsageCostKind.Unknown);
    }

    internal static UsageRecord? ParseCost(JsonElement row, string connectionId)
    {
        if (!row.TryGetProperty("starting_at", out var startValue) || !DateTimeOffset.TryParse(startValue.GetString(), CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out var at) ||
            !row.TryGetProperty("group", out var group) || !row.TryGetProperty("cost", out var cost) || !cost.TryGetProperty("amount", out var amountValue) ||
            !decimal.TryParse(amountValue.GetString(), NumberStyles.Number, CultureInfo.InvariantCulture, out var cents)) return null;
        var model = group.TryGetProperty("model", out var modelValue) && modelValue.ValueKind == JsonValueKind.String ? modelValue.GetString() : null;
        return new UsageRecord(SourceKey(at, model), connectionId, "claude", at, model, Amount: cents / 100m, Currency: "USD", CostKind: UsageCostKind.ProviderReported);
    }

    private static string SourceKey(DateTimeOffset at, string? model) => "anthropic:" + at.ToUniversalTime().ToString("O", CultureInfo.InvariantCulture) + ":" + (model ?? "other");
    private static long Long(JsonElement element, string property) => element.TryGetProperty(property, out var value) && value.TryGetInt64(out var number) ? number : 0;
    private static string Encode(DateTimeOffset value) => Uri.EscapeDataString(value.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", CultureInfo.InvariantCulture));
    private static DateTimeOffset Max(DateTimeOffset a, DateTimeOffset b) => a > b ? a : b;
    private static bool IsExpected(Exception ex) => ex is HttpRequestException or TaskCanceledException or IOException or JsonException or InvalidDataException;
    private static string SafeError(Exception ex) => ex switch
    {
        HttpRequestException { StatusCode: HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden } => L.T("Chave recusada ou sem escopo de Analytics.", "Key rejected or missing Analytics scope."),
        HttpRequestException { StatusCode: { } code } => L.T($"Anthropic respondeu HTTP {(int)code}.", $"Anthropic returned HTTP {(int)code}."),
        TaskCanceledException => L.T("A consulta excedeu 25 segundos.", "The request timed out after 25 seconds."),
        _ => L.T("Falha ao ler a Analytics API. Verifique conexão e configuração.", "Analytics API read failed. Check connectivity and configuration.")
    };

    public void Dispose()
    {
        _gate.Dispose();
        if (_ownsClient) _http.Dispose();
    }
}

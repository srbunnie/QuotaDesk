using System.Text.Json;

namespace AIUsageMonitor;

/// <summary>Stores provider connection metadata only; credentials belong in <see cref="UsageCredentialStore"/>.</summary>
internal sealed class UsageConnectionStore
{
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web)
    {
        WriteIndented = true,
        PropertyNameCaseInsensitive = true
    };

    private readonly string _path;
    private readonly object _gate = new();

    public UsageConnectionStore(string? directory = null) =>
        _path = directory is null ? AppPaths.UsageConnectionsPath : Path.Combine(directory, "usage-connections.json");

    public IReadOnlyList<UsageConnection> Load()
    {
        lock (_gate)
        {
            if (!File.Exists(_path)) return [];
            try
            {
                var connections = JsonSerializer.Deserialize<List<UsageConnection>>(File.ReadAllText(_path), JsonOptions) ?? [];
                Validate(connections);
                return connections;
            }
            catch (JsonException ex)
            {
                throw new InvalidDataException("A configuração local de providers está inválida.", ex);
            }
        }
    }

    public void Save(IReadOnlyList<UsageConnection> connections)
    {
        ArgumentNullException.ThrowIfNull(connections);
        Validate(connections);
        lock (_gate)
        {
            var directory = Path.GetDirectoryName(Path.GetFullPath(_path))!;
            Directory.CreateDirectory(directory);
            var temporary = _path + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                File.WriteAllText(temporary, JsonSerializer.Serialize(connections, JsonOptions));
                File.Move(temporary, _path, overwrite: true);
            }
            finally
            {
                try { if (File.Exists(temporary)) File.Delete(temporary); }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            }
        }
    }

    private static void Validate(IReadOnlyList<UsageConnection> connections)
    {
        if (connections.Count > 100) throw new InvalidDataException("O limite local de 100 conexões foi excedido.");
        var ids = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var connection in connections)
        {
            if (connection is null || !Guid.TryParseExact(connection.Id, "N", out _) ||
                string.IsNullOrWhiteSpace(connection.DisplayName) || connection.DisplayName.Length > 80 ||
                string.IsNullOrWhiteSpace(connection.ProviderId) || connection.ProviderId.Length > 40 ||
                string.IsNullOrWhiteSpace(connection.OptionId) || connection.OptionId.Length > 40)
                throw new InvalidDataException("Uma conexão local contém campos inválidos.");
            if (!ids.Add(connection.Id)) throw new InvalidDataException("O ID de conexão está duplicado.");
            if (UsageProviderCatalog.FindConnection(connection.ProviderId, connection.OptionId) is not { } option ||
                option.BillingMode != connection.BillingMode)
                throw new InvalidDataException("A conexão não corresponde a um provider e modo de cobrança conhecidos.");
            if (connection.AccountLabel is { Length: > 120 } || connection.WorkspaceId is { Length: > 120 })
                throw new InvalidDataException("O nome da conta ou workspace é muito longo.");
            if (connection.Endpoint is { } endpoint &&
                (!Uri.TryCreate(endpoint, UriKind.Absolute, out var uri) ||
                 (uri.Scheme != Uri.UriSchemeHttps && !(uri.Scheme == Uri.UriSchemeHttp && uri.IsLoopback))))
                throw new InvalidDataException("A URL da conexão precisa usar HTTPS ou loopback local.");
        }
        var active = connections.Where(x => x.Enabled && x.ProviderId == "claude" && x.OptionId == "api").ToArray();
        for (var i = 0; i < active.Length; i++)
        for (var j = i + 1; j < active.Length; j++)
            if (active[i].WorkspaceId is null || active[j].WorkspaceId is null)
                throw new InvalidDataException("Conexões Anthropic ativas em paralelo precisam informar o workspace de cada origem.");
        foreach (var group in connections.Where(x => x.Enabled && UsageProviderCatalog.FindConnection(x.ProviderId, x.OptionId)?.SourceKind == UsageSourceKind.LocalQuota)
                     .GroupBy(x => x.ProviderId + ":" + x.OptionId, StringComparer.OrdinalIgnoreCase))
            if (group.Count() > 1) throw new InvalidDataException("Esta fonte local só permite uma conexão ativa por conta atualmente selecionada.");
    }
}

using System.Globalization;
using System.Text.Json;
using Microsoft.Data.Sqlite;

namespace AIUsageMonitor;

/// <summary>Local-only normalized usage and quota store. It never receives raw provider payloads or credentials.</summary>
internal sealed class UsageStore
{
    private const int SchemaVersion = 1;
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web);
    private readonly string _path;
    private readonly string _connectionString;
    private readonly SemaphoreSlim _writeGate = new(1, 1);

    public UsageStore(string? path = null)
    {
        _path = path ?? AppPaths.UsageDatabasePath;
        _connectionString = new SqliteConnectionStringBuilder
        {
            DataSource = _path,
            Mode = SqliteOpenMode.ReadWriteCreate,
            Cache = SqliteCacheMode.Private,
            Pooling = false
        }.ToString();
    }

    public async Task InitializeAsync(CancellationToken cancellationToken = default)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(_path))!);
        await using var connection = await OpenAsync(cancellationToken).ConfigureAwait(false);
        await using (var versionCommand = connection.CreateCommand())
        {
            versionCommand.CommandText = "PRAGMA user_version;";
            var version = Convert.ToInt32(await versionCommand.ExecuteScalarAsync(cancellationToken).ConfigureAwait(false), CultureInfo.InvariantCulture);
            if (version > SchemaVersion) throw new InvalidDataException("O banco de uso foi criado por uma versÃ£o mais nova do QuotaDesk.");
        }
        await using (var command = connection.CreateCommand())
        {
            command.CommandText = """
                PRAGMA journal_mode = WAL;
                PRAGMA foreign_keys = ON;
                CREATE TABLE IF NOT EXISTS usage_records (
                    connection_id TEXT NOT NULL,
                    source_key TEXT NOT NULL,
                    provider_id TEXT NOT NULL,
                    occurred_at TEXT NOT NULL,
                    model_id TEXT NULL,
                    input_tokens INTEGER NULL,
                    output_tokens INTEGER NULL,
                    cache_read_tokens INTEGER NULL,
                    cache_write_tokens INTEGER NULL,
                    amount TEXT NULL,
                    currency TEXT NULL,
                    cost_kind INTEGER NOT NULL,
                    PRIMARY KEY (connection_id, source_key)
                );
                CREATE INDEX IF NOT EXISTS ix_usage_records_time ON usage_records(occurred_at);
                CREATE INDEX IF NOT EXISTS ix_usage_records_provider_time ON usage_records(provider_id, occurred_at);
                CREATE TABLE IF NOT EXISTS usage_limit_snapshots (
                    connection_id TEXT NOT NULL,
                    checked_at TEXT NOT NULL,
                    provider_id TEXT NOT NULL,
                    account_label TEXT NOT NULL,
                    stale INTEGER NOT NULL,
                    unavailable_reason TEXT NULL,
                    windows_json TEXT NOT NULL,
                    PRIMARY KEY (connection_id, checked_at)
                );
                CREATE INDEX IF NOT EXISTS ix_usage_limits_time ON usage_limit_snapshots(checked_at);
                PRAGMA user_version = 1;
                """;
            await command.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
        }
    }

    public async Task UpsertUsageAsync(IReadOnlyList<UsageRecord> records, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(records);
        foreach (var record in records) Validate(record);
        if (records.Count == 0) return;
        await _writeGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await using var connection = await OpenAsync(cancellationToken).ConfigureAwait(false);
            using var transaction = connection.BeginTransaction();
            foreach (var record in records)
            {
                await using var command = connection.CreateCommand();
                command.Transaction = transaction;
                command.CommandText = """
                    INSERT INTO usage_records(connection_id,source_key,provider_id,occurred_at,model_id,
                        input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,amount,currency,cost_kind)
                    VALUES($connection,$key,$provider,$at,$model,$input,$output,$cacheRead,$cacheWrite,$amount,$currency,$kind)
                    ON CONFLICT(connection_id,source_key) DO UPDATE SET
                        provider_id=excluded.provider_id, occurred_at=excluded.occurred_at, model_id=excluded.model_id,
                        input_tokens=excluded.input_tokens, output_tokens=excluded.output_tokens,
                        cache_read_tokens=excluded.cache_read_tokens, cache_write_tokens=excluded.cache_write_tokens,
                        amount=excluded.amount, currency=excluded.currency, cost_kind=excluded.cost_kind;
                    """;
                command.Parameters.AddWithValue("$connection", record.ConnectionId);
                command.Parameters.AddWithValue("$key", record.SourceKey);
                command.Parameters.AddWithValue("$provider", record.ProviderId);
                command.Parameters.AddWithValue("$at", Utc(record.At));
                command.Parameters.AddWithValue("$model", (object?)record.ModelId ?? DBNull.Value);
                command.Parameters.AddWithValue("$input", Db(record.InputTokens));
                command.Parameters.AddWithValue("$output", Db(record.OutputTokens));
                command.Parameters.AddWithValue("$cacheRead", Db(record.CacheReadTokens));
                command.Parameters.AddWithValue("$cacheWrite", Db(record.CacheWriteTokens));
                command.Parameters.AddWithValue("$amount", record.Amount?.ToString(CultureInfo.InvariantCulture) ?? (object)DBNull.Value);
                command.Parameters.AddWithValue("$currency", (object?)record.Currency ?? DBNull.Value);
                command.Parameters.AddWithValue("$kind", (int)record.CostKind);
                await command.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
            }
            await transaction.CommitAsync(cancellationToken).ConfigureAwait(false);
        }
        finally { _writeGate.Release(); }
    }

    public async Task SaveLimitsAsync(UsageLimitSnapshot snapshot, CancellationToken cancellationToken = default)
    {
        Validate(snapshot);
        if (snapshot.CheckedAt is not { } checkedAt) throw new InvalidDataException("Um snapshot de limite precisa ter horÃ¡rio de consulta.");
        await _writeGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await using var connection = await OpenAsync(cancellationToken).ConfigureAwait(false);
            await using var command = connection.CreateCommand();
            command.CommandText = """
                INSERT INTO usage_limit_snapshots(connection_id,checked_at,provider_id,account_label,stale,unavailable_reason,windows_json)
                VALUES($connection,$at,$provider,$account,$stale,$reason,$windows)
                ON CONFLICT(connection_id,checked_at) DO UPDATE SET provider_id=excluded.provider_id,
                    account_label=excluded.account_label, stale=excluded.stale,
                    unavailable_reason=excluded.unavailable_reason, windows_json=excluded.windows_json;
                """;
            command.Parameters.AddWithValue("$connection", snapshot.ConnectionId);
            command.Parameters.AddWithValue("$at", Utc(checkedAt));
            command.Parameters.AddWithValue("$provider", snapshot.ProviderId);
            command.Parameters.AddWithValue("$account", snapshot.AccountLabel);
            command.Parameters.AddWithValue("$stale", snapshot.Stale ? 1 : 0);
            command.Parameters.AddWithValue("$reason", (object?)snapshot.UnavailableReason ?? DBNull.Value);
            command.Parameters.AddWithValue("$windows", JsonSerializer.Serialize(snapshot.Windows, JsonOptions));
            await command.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
        }
        finally { _writeGate.Release(); }
    }

    public async Task<IReadOnlyList<UsageRecord>> QueryUsageAsync(UsageQuery query, CancellationToken cancellationToken = default)
    {
        Validate(query);
        await using var connection = await OpenAsync(cancellationToken).ConfigureAwait(false);
        await using var command = connection.CreateCommand();
        command.CommandText = """
            SELECT source_key, connection_id, provider_id, occurred_at, model_id, input_tokens, output_tokens,
                cache_read_tokens, cache_write_tokens, amount, currency, cost_kind
            FROM usage_records
            WHERE occurred_at >= $from AND occurred_at < $to
                AND ($provider IS NULL OR provider_id = $provider)
                AND ($connection IS NULL OR connection_id = $connection)
            ORDER BY occurred_at;
            """;
        command.Parameters.AddWithValue("$from", Utc(query.From));
        command.Parameters.AddWithValue("$to", Utc(query.To));
        command.Parameters.AddWithValue("$provider", (object?)query.ProviderId ?? DBNull.Value);
        command.Parameters.AddWithValue("$connection", (object?)query.ConnectionId ?? DBNull.Value);
        var records = new List<UsageRecord>();
        await using var reader = await command.ExecuteReaderAsync(cancellationToken).ConfigureAwait(false);
        while (await reader.ReadAsync(cancellationToken).ConfigureAwait(false))
        {
            records.Add(new UsageRecord(reader.GetString(0), reader.GetString(1), reader.GetString(2),
                DateTimeOffset.Parse(reader.GetString(3), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind),
                reader.IsDBNull(4) ? null : reader.GetString(4), NullableLong(reader, 5), NullableLong(reader, 6),
                NullableLong(reader, 7), NullableLong(reader, 8), NullableDecimal(reader, 9),
                reader.IsDBNull(10) ? null : reader.GetString(10), (UsageCostKind)reader.GetInt32(11)));
        }
        return records;
    }

    public async Task<IReadOnlyList<UsageLimitSnapshot>> QueryLimitsAsync(UsageQuery query, CancellationToken cancellationToken = default)
    {
        Validate(query);
        await using var connection = await OpenAsync(cancellationToken).ConfigureAwait(false);
        await using var command = connection.CreateCommand();
        command.CommandText = """
            SELECT connection_id, provider_id, account_label, windows_json, checked_at, stale, unavailable_reason
            FROM usage_limit_snapshots
            WHERE checked_at >= $from AND checked_at < $to
                AND ($provider IS NULL OR provider_id = $provider)
                AND ($connection IS NULL OR connection_id = $connection)
            ORDER BY checked_at DESC;
            """;
        command.Parameters.AddWithValue("$from", Utc(query.From));
        command.Parameters.AddWithValue("$to", Utc(query.To));
        command.Parameters.AddWithValue("$provider", (object?)query.ProviderId ?? DBNull.Value);
        command.Parameters.AddWithValue("$connection", (object?)query.ConnectionId ?? DBNull.Value);
        var snapshots = new List<UsageLimitSnapshot>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        await using var reader = await command.ExecuteReaderAsync(cancellationToken).ConfigureAwait(false);
        while (await reader.ReadAsync(cancellationToken).ConfigureAwait(false))
        {
            var id = reader.GetString(0);
            if (!seen.Add(id)) continue; // dashboard uses the latest reading for each connection
            var windows = JsonSerializer.Deserialize<List<LimitWindow>>(reader.GetString(3), JsonOptions) ?? [];
            snapshots.Add(new UsageLimitSnapshot(id, reader.GetString(1), reader.GetString(2), windows,
                DateTimeOffset.Parse(reader.GetString(4), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind),
                reader.GetInt32(5) != 0, reader.IsDBNull(6) ? null : reader.GetString(6)));
        }
        return snapshots;
    }

    public async Task PruneAsync(DateTimeOffset before, CancellationToken cancellationToken = default)
    {
        await _writeGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await using var connection = await OpenAsync(cancellationToken).ConfigureAwait(false);
            using var transaction = connection.BeginTransaction();
            await using (var usage = connection.CreateCommand())
            {
                usage.Transaction = transaction;
                usage.CommandText = "DELETE FROM usage_records WHERE occurred_at < $before;";
                usage.Parameters.AddWithValue("$before", Utc(before));
                await usage.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
            }
            await using (var limits = connection.CreateCommand())
            {
                limits.Transaction = transaction;
                limits.CommandText = "DELETE FROM usage_limit_snapshots WHERE checked_at < $before;";
                limits.Parameters.AddWithValue("$before", Utc(before));
                await limits.ExecuteNonQueryAsync(cancellationToken).ConfigureAwait(false);
            }
            await transaction.CommitAsync(cancellationToken).ConfigureAwait(false);
        }
        finally { _writeGate.Release(); }
    }

    private async Task<SqliteConnection> OpenAsync(CancellationToken cancellationToken)
    {
        var connection = new SqliteConnection(_connectionString);
        try
        {
            await connection.OpenAsync(cancellationToken).ConfigureAwait(false);
            return connection;
        }
        catch { await connection.DisposeAsync().ConfigureAwait(false); throw; }
    }

    private static void Validate(UsageRecord record)
    {
        if (string.IsNullOrWhiteSpace(record.SourceKey) || record.SourceKey.Length > 300 ||
            !Guid.TryParseExact(record.ConnectionId, "N", out _) || UsageProviderCatalog.Find(record.ProviderId) is null ||
            record.At == default || record.InputTokens < 0 || record.OutputTokens < 0 ||
            record.CacheReadTokens < 0 || record.CacheWriteTokens < 0 || record.Amount < 0)
            throw new InvalidDataException("O registro de uso contÃ©m campos invÃ¡lidos.");
        if (record.Currency is { Length: > 12 }) throw new InvalidDataException("A moeda do registro Ã© invÃ¡lida.");
    }

    private static void Validate(UsageLimitSnapshot snapshot)
    {
        if (!Guid.TryParseExact(snapshot.ConnectionId, "N", out _) || UsageProviderCatalog.Find(snapshot.ProviderId) is null ||
            snapshot.AccountLabel.Length > 120 || snapshot.Windows.Any(w => !double.IsFinite(w.UsedPercent) || w.UsedPercent is < 0 or > 100))
            throw new InvalidDataException("O snapshot de limite contÃ©m campos invÃ¡lidos.");
    }

    private static void Validate(UsageQuery query)
    {
        if (query.From >= query.To || (query.ProviderId is not null && UsageProviderCatalog.Find(query.ProviderId) is null) ||
            (query.ConnectionId is not null && !Guid.TryParseExact(query.ConnectionId, "N", out _)))
            throw new ArgumentException("O filtro de uso Ã© invÃ¡lido.", nameof(query));
    }

    private static string Utc(DateTimeOffset value) => value.ToUniversalTime().ToString("O", CultureInfo.InvariantCulture);
    private static object Db(long? value) => value.HasValue ? value.Value : DBNull.Value;
    private static long? NullableLong(SqliteDataReader reader, int index) => reader.IsDBNull(index) ? null : reader.GetInt64(index);
    private static decimal? NullableDecimal(SqliteDataReader reader, int index) => reader.IsDBNull(index)
        ? null : decimal.Parse(reader.GetString(index), CultureInfo.InvariantCulture);
}

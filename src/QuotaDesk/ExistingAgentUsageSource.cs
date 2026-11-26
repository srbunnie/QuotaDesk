namespace AIUsageMonitor;

/// <summary>Adapts an existing read-only quota source without claiming that its limits are token or spend history.</summary>
internal sealed class ExistingAgentUsageSource(UsageConnection connection, IAgentSource source) : IUsageSource
{
    public UsageConnection Connection { get; } = connection;
    public UsageCapabilities Capabilities => UsageProviderCatalog.FindConnection(Connection.ProviderId, Connection.OptionId)?.Capabilities ?? new(false, false, false, false);

    public async Task<UsageConnectionStatus> VerifyAsync(CancellationToken cancellationToken)
    {
        await source.RefreshQuotaAsync(true).WaitAsync(TimeSpan.FromSeconds(25), cancellationToken).ConfigureAwait(false);
        var snapshot = source.GetStatus(DateTimeOffset.UtcNow).Quota;
        return new(snapshot.Windows.Count > 0, DateTimeOffset.UtcNow, snapshot.Error ?? snapshot.Note, snapshot.Stale);
    }

    public Task<IReadOnlyList<UsageRecord>> ReadUsageAsync(DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult<IReadOnlyList<UsageRecord>>([]);
    }

    public async Task<UsageLimitSnapshot> ReadLimitsAsync(CancellationToken cancellationToken)
    {
        await source.RefreshQuotaAsync(true).WaitAsync(TimeSpan.FromSeconds(25), cancellationToken).ConfigureAwait(false);
        var snapshot = source.GetStatus(DateTimeOffset.UtcNow).Quota;
        return new UsageLimitSnapshot(Connection.Id, Connection.ProviderId,
            Connection.AccountLabel ?? Connection.DisplayName, snapshot.Windows, snapshot.UpdatedAt,
            snapshot.Stale, snapshot.Error);
    }

    public void Dispose() { }
}

/// <summary>Reads Codex account rate limits via its local app-server; it never sends a model request.</summary>
internal sealed class CodexSubscriptionUsageSource(UsageConnection connection) : IUsageSource
{
    public UsageConnection Connection { get; } = connection;
    public UsageCapabilities Capabilities => UsageProviderCatalog.FindConnection("codex", "subscription")!.Capabilities;

    public async Task<UsageConnectionStatus> VerifyAsync(CancellationToken cancellationToken)
    {
        var snapshot = await CodexClient.ReadAsync(cancellationToken).ConfigureAwait(false);
        return new(snapshot.Windows.Count > 0, DateTimeOffset.UtcNow, snapshot.Error, snapshot.Stale);
    }

    public Task<IReadOnlyList<UsageRecord>> ReadUsageAsync(DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult<IReadOnlyList<UsageRecord>>([]);
    }

    public async Task<UsageLimitSnapshot> ReadLimitsAsync(CancellationToken cancellationToken)
    {
        var snapshot = await CodexClient.ReadAsync(cancellationToken).ConfigureAwait(false);
        return new UsageLimitSnapshot(Connection.Id, Connection.ProviderId, Connection.AccountLabel ?? Connection.DisplayName,
            snapshot.Windows, snapshot.UpdatedAt, snapshot.Stale, snapshot.Error);
    }

    public void Dispose() { }
}

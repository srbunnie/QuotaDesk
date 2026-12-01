namespace AIUsageMonitor;

/// <summary>Wraps QuotaDesk's existing local Claude quota reader; it never calls Claude or reads credentials.</summary>
internal sealed class ClaudeSubscriptionUsageSource(UsageConnection connection) : IUsageSource
{
    public UsageConnection Connection { get; } = connection;
    public UsageCapabilities Capabilities => UsageProviderCatalog.FindConnection("claude", "subscription")!.Capabilities;

    public Task<UsageConnectionStatus> VerifyAsync(CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        var snapshot = ClaudeQuota.Read(DateTimeOffset.UtcNow);
        return Task.FromResult(new UsageConnectionStatus(snapshot.Windows.Count > 0, DateTimeOffset.UtcNow,
            snapshot.Error ?? snapshot.Note, snapshot.Stale));
    }

    public Task<IReadOnlyList<UsageRecord>> ReadUsageAsync(DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult<IReadOnlyList<UsageRecord>>([]); // Subscription quotas do not expose token or spend history.
    }

    public Task<UsageLimitSnapshot> ReadLimitsAsync(CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        var snapshot = ClaudeQuota.Read(DateTimeOffset.UtcNow);
        return Task.FromResult(new UsageLimitSnapshot(Connection.Id, Connection.ProviderId,
            Connection.AccountLabel ?? Connection.DisplayName, snapshot.Windows, snapshot.UpdatedAt,
            snapshot.Stale, snapshot.Error));
    }

    public void Dispose() { }
}

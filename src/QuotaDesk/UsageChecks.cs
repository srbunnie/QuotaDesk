using System.Text;

namespace AIUsageMonitor;

/// <summary>Offline checks for local provider connections and secret storage.</summary>
internal static class UsageChecks
{
    public static void Run(string outputPath)
    {
        var checks = new List<string>();
        void Check(bool passed, string name)
        {
            if (!passed) throw new InvalidOperationException("Usage check failed: " + name);
            checks.Add("PASS " + name);
        }

        var claude = UsageProviderCatalog.Find("claude")
            ?? throw new InvalidOperationException("Claude usage provider is missing.");
        var subscription = claude.Connections.Single(x => x.Id == "subscription");
        var api = claude.Connections.Single(x => x.Id == "api");
        Check(subscription.BillingMode == BillingMode.Subscription && subscription.Capabilities.ReadsLimits,
            "Claude subscription and API are distinct connection types");
        Check(api.BillingMode == BillingMode.TokenMetered && api.Capabilities.ReadsTokenUsage && api.Capabilities.ReadsActualCost,
            "Anthropic API connection declares token and cost reporting");

        var directory = Path.Combine(Path.GetTempPath(), "quotadesk-usage-check-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        try
        {
            var subscriptionConnection = new UsageConnection(Guid.NewGuid().ToString("N"), "claude", "subscription",
                "Claude pessoal", BillingMode.Subscription, true, DateTimeOffset.Parse("2026-11-25T12:00:00Z"));
            var apiConnection = new UsageConnection(Guid.NewGuid().ToString("N"), "claude", "api",
                "Anthropic API", BillingMode.TokenMetered, true, DateTimeOffset.Parse("2026-11-25T12:00:00Z"), WorkspaceId: "workspace-dev");
            var connectionStore = new UsageConnectionStore(directory);
            connectionStore.Save([subscriptionConnection, apiConnection]);
            var loaded = connectionStore.Load();
            Check(loaded.Count == 2 && loaded.Select(x => x.Id).Distinct(StringComparer.Ordinal).Count() == 2 &&
                  loaded.Select(x => x.BillingMode).ToHashSet().SetEquals([BillingMode.Subscription, BillingMode.TokenMetered]),
                "same provider keeps simultaneous subscription and API connections independent");

            var secret = "local-test-secret-" + Guid.NewGuid().ToString("N");
            var credentials = new UsageCredentialStore(directory);
            credentials.Save(apiConnection.Id, secret);
            var credentialFiles = Directory.GetFiles(directory, "usage-credential-*.dat");
            Check(credentials.Get(apiConnection.Id) == secret && credentialFiles.Length == 1 &&
                  !Encoding.UTF8.GetString(File.ReadAllBytes(credentialFiles[0])).Contains(secret, StringComparison.Ordinal),
                "credential round-trips locally without plaintext on disk");

            var config = File.ReadAllText(Path.Combine(directory, "usage-connections.json"));
            Check(!config.Contains(secret, StringComparison.Ordinal), "connection config never stores credentials");

            var duplicate = new UsageConnection(subscriptionConnection.Id, "claude", "api", "Duplicada",
                BillingMode.TokenMetered, true, DateTimeOffset.UtcNow);
            var rejected = false;
            try { connectionStore.Save([subscriptionConnection, duplicate]); }
            catch (InvalidDataException) { rejected = true; }
            Check(rejected && connectionStore.Load().Count == 2,
                "duplicate connection ID is rejected without replacing valid configuration");

            var now = DateTimeOffset.Parse("2026-11-25T12:00:00Z");
            var oldConnection = new UsageConnection(Guid.NewGuid().ToString("N"), "claude", "api", "Anthropic antiga",
                BillingMode.TokenMetered, true, now.AddDays(-10), WorkspaceId: "workspace-old");
            Check(apiConnection.WorkspaceId != oldConnection.WorkspaceId && apiConnection.WorkspaceId is not null && oldConnection.WorkspaceId is not null,
                "separate Anthropic workspace scopes stay explicit");
            connectionStore.Save([subscriptionConnection, apiConnection, oldConnection]);
            var usageStore = new UsageStore(Path.Combine(directory, "usage.db"));
            usageStore.InitializeAsync().GetAwaiter().GetResult();
            var first = new UsageRecord("event-1", apiConnection.Id, "claude", now.AddHours(-2), "claude-sonnet",
                InputTokens: 100, OutputTokens: 20, CacheReadTokens: 50, CacheWriteTokens: 10,
                Amount: 0.25m, Currency: "USD", CostKind: UsageCostKind.ProviderReported);
            var second = new UsageRecord("event-2", apiConnection.Id, "claude", now.AddHours(-1), "claude-opus",
                InputTokens: 80, OutputTokens: 10, Amount: 0.10m, Currency: "USD",
                CostKind: UsageCostKind.ProviderReported);
            var old = new UsageRecord("event-old", oldConnection.Id, "claude", now.AddDays(-9), "claude-sonnet",
                InputTokens: 5, OutputTokens: 2, Amount: 0.01m, Currency: "USD",
                CostKind: UsageCostKind.ProviderReported);
            usageStore.UpsertUsageAsync([first, second, old], CancellationToken.None).GetAwaiter().GetResult();
            usageStore.UpsertUsageAsync([first, second], CancellationToken.None).GetAwaiter().GetResult();
            var range = new UsageQuery(now.AddDays(-1), now.AddSeconds(1), UsageResolution.Day, ProviderId: "claude");
            var inRange = usageStore.QueryUsageAsync(range, CancellationToken.None).GetAwaiter().GetResult();
            Check(inRange.Count == 2 && inRange.Sum(x => x.InputTokens) == 180,
                "usage query is date/provider filtered and repeated scans do not duplicate records");
            var summary = new UsageAggregation(usageStore).GetSummaryAsync(range, CancellationToken.None).GetAwaiter().GetResult();
            Check(summary.InputTokens == 180 && summary.OutputTokens == 30 && summary.ActualCost == 0.35m,
                "usage aggregation keeps actual cost and token totals");

            var limits = new UsageLimitSnapshot(apiConnection.Id, "claude", "Anthropic API",
                [new LimitWindow("Mensal", 35, now.AddDays(5), WindowKind.Other)], now);
            usageStore.SaveLimitsAsync(limits, CancellationToken.None).GetAwaiter().GetResult();
            var savedLimits = usageStore.QueryLimitsAsync(range, CancellationToken.None).GetAwaiter().GetResult();
            Check(savedLimits.Count == 1 && savedLimits[0].Windows.Single().UsedPercent == 35,
                $"normalized quota snapshots persist locally (count={savedLimits.Count}, value={(savedLimits.Count == 0 ? -1 : savedLimits[0].Windows.SingleOrDefault()?.UsedPercent ?? -2)})");

            var fakeHttp = new HttpClient(new StubAnthropicHandler());
            using (var source = new AnthropicApiUsageSource(apiConnection, credentials, fakeHttp))
            {
                var apiRecords = source.ReadUsageAsync(now.AddDays(-85), now.AddDays(-84), CancellationToken.None).GetAwaiter().GetResult();
                Check(apiRecords.Count == 1 && apiRecords[0].ConnectionId == apiConnection.Id &&
                      apiRecords[0].InputTokens == 100 && apiRecords[0].CacheWriteTokens == 20 &&
                      apiRecords[0].CacheReadTokens == 30 && apiRecords[0].OutputTokens == 40 &&
                      apiRecords[0].Amount == 12.34m && apiRecords[0].Currency == "USD" &&
                      apiRecords[0].CostKind == UsageCostKind.ProviderReported,
                    $"official analytics reader joins documented token and cost rows without a live request (count={apiRecords.Count}, id={(apiRecords.Count == 0 ? "" : apiRecords[0].ConnectionId)}, tokens={(apiRecords.Count == 0 ? -1 : apiRecords[0].InputTokens)}, write={(apiRecords.Count == 0 ? -1 : apiRecords[0].CacheWriteTokens)}, read={(apiRecords.Count == 0 ? -1 : apiRecords[0].CacheReadTokens)}, out={(apiRecords.Count == 0 ? -1 : apiRecords[0].OutputTokens)}, amount={(apiRecords.Count == 0 ? -1 : apiRecords[0].Amount)}, currency={(apiRecords.Count == 0 ? "" : apiRecords[0].Currency)}, kind={(apiRecords.Count == 0 ? "" : apiRecords[0].CostKind.ToString())})");
            }
            fakeHttp.Dispose();

            usageStore.PruneAsync(now.AddDays(-2), CancellationToken.None).GetAwaiter().GetResult();
            var retained = usageStore.QueryUsageAsync(new UsageQuery(now.AddDays(-30), now, UsageResolution.Day),
                CancellationToken.None).GetAwaiter().GetResult();
            Check(retained.Count == 2, "usage retention removes only expired local records");
        }
        finally
        {
            var fullPath = Path.GetFullPath(directory);
            var tempRoot = Path.GetFullPath(Path.GetTempPath());
            if (fullPath.StartsWith(tempRoot, StringComparison.OrdinalIgnoreCase) &&
                Path.GetFileName(fullPath).StartsWith("quotadesk-usage-check-", StringComparison.Ordinal))
                Directory.Delete(fullPath, recursive: true);
        }

        var reportDirectory = Path.GetDirectoryName(Path.GetFullPath(outputPath));
        if (!string.IsNullOrEmpty(reportDirectory)) Directory.CreateDirectory(reportDirectory);
        File.WriteAllLines(outputPath, checks, Encoding.UTF8);
    }

    private sealed class StubAnthropicHandler : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            if (request.Headers.GetValues("anthropic-beta").Single() != "analytics-usage-cost-2026-08-24" ||
                request.Headers.GetValues("anthropic-version").Single() != "2026-10-21" ||
                request.Headers.GetValues("x-api-key").Single().Length == 0)
                throw new InvalidOperationException("Anthropic Analytics request headers are incomplete.");
            var isUsage = request.RequestUri!.AbsolutePath.EndsWith("/usage", StringComparison.Ordinal);
            var payload = isUsage
                ? """{"data":[{"starting_at":"2026-09-01T00:00:00Z","ending_at":"2026-09-02T00:00:00Z","group":{"model":"claude-sonnet-test"},"usage":{"uncached_input_tokens":100,"cache_creation":{"ephemeral_5m_input_tokens":10,"ephemeral_1h_input_tokens":10},"cache_read_input_tokens":30,"output_tokens":40}}],"has_more":false,"data_refreshed_at":"2026-09-03T00:00:00Z"}"""
                : """{"data":[{"starting_at":"2026-09-01T00:00:00Z","ending_at":"2026-09-02T00:00:00Z","group":{"model":"claude-sonnet-test"},"cost":{"currency":"USD","amount":"1234.000000","list_amount":"1500.000000"}}],"has_more":false,"data_refreshed_at":"2026-09-03T00:00:00Z"}""";
            return Task.FromResult(new HttpResponseMessage(System.Net.HttpStatusCode.OK) { Content = new StringContent(payload) });
        }
    }
}

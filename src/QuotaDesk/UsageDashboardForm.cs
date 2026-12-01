using System.Drawing;
using System.Windows.Forms;

namespace AIUsageMonitor;

/// <summary>Cost, token and quota views over local records. Opening it only reads SQLite; refresh is explicit.</summary>
internal sealed class UsageDashboardForm : Form
{
    private readonly UsageStore _store;
    private readonly UsageAggregation _aggregation;
    private readonly IReadOnlyList<UsageConnection> _connections;
    private readonly Func<CancellationToken, Task> _refresh;
    private readonly ComboBox _range = new();
    private readonly ComboBox _provider = new();
    private readonly ComboBox _connection = new();
    private readonly Label _state = new();
    private readonly Label _headline = new();
    private readonly Label _subhead = new();
    private readonly Label[] _metrics = new Label[5];
    private readonly Label[] _metricCaptions = new Label[5];
    private readonly UsageChart _chart = new();
    private readonly DataGridView _details = new();
    private readonly FlowLayoutPanel _limitCards = new();
    private readonly Button _refreshButton;
    private string _view = "cost";
    private DateTimeOffset? _lastUpdated;
    private bool _refreshWarning;
    private static readonly TimeSpan[] Ranges = [TimeSpan.FromHours(24), TimeSpan.FromDays(7), TimeSpan.FromDays(30), TimeSpan.FromDays(90)];

    public UsageDashboardForm(UsageStore store, UsageAggregation aggregation, IReadOnlyList<UsageConnection> connections,
        Func<CancellationToken, Task> refresh)
    {
        _store = store;
        _aggregation = aggregation;
        _connections = connections;
        _refresh = refresh;
        Text = L.T("Uso · QuotaDesk", "Usage · QuotaDesk");
        StartPosition = FormStartPosition.CenterScreen;
        MinimumSize = new Size(900, 650);
        ClientSize = new Size(1200, 790);
        BackColor = Theme.Bg;
        ForeColor = Theme.Text;
        Font = new Font("Segoe UI", 10);

        var header = new Label { Text = L.T("Uso", "Usage"), Font = new Font("Segoe UI", 18, FontStyle.Bold), Location = new Point(22, 16), AutoSize = true, ForeColor = Theme.Text };
        Controls.Add(header);
        var toolbar = new FlowLayoutPanel { Location = new Point(170, 17), Size = new Size(1010, 38), Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right, WrapContents = false, BackColor = Theme.Bg };
        ConfigureFilter(_range, [L.T("Últimas 24 h", "Last 24 hours"), L.T("7 dias", "7 days"), L.T("30 dias", "30 days"), L.T("90 dias", "90 days")], 2, 130);
        ConfigureFilter(_provider, [], 0, 185);
        ConfigureFilter(_connection, [], 0, 210);
        _refreshButton = Button(L.T("Atualizar", "Refresh"), Theme.Blue, () => _ = RefreshAsync());
        toolbar.Controls.AddRange([_range, _provider, _connection, _refreshButton]);
        Controls.Add(toolbar);
        _range.SelectedIndexChanged += (_, _) => _ = LoadLocalAsync();
        _provider.SelectedIndexChanged += (_, _) => RebuildConnectionsAndLoad();
        _connection.SelectedIndexChanged += (_, _) => _ = LoadLocalAsync();
        PopulateProviders();

        var tabs = new FlowLayoutPanel { Location = new Point(22, 68), Size = new Size(560, 42), WrapContents = false, BackColor = Theme.Bg };
        tabs.Controls.Add(Button(L.T("Custo", "Cost"), Color.FromArgb(40, 40, 46), () => SetView("cost")));
        tabs.Controls.Add(Button(L.T("Tokens", "Tokens"), Color.FromArgb(40, 40, 46), () => SetView("tokens")));
        tabs.Controls.Add(Button(L.T("Limites", "Limits"), Color.FromArgb(40, 40, 46), () => SetView("limits")));
        _state.Location = new Point(710, 76);
        _state.Size = new Size(470, 24);
        _state.TextAlign = ContentAlignment.MiddleRight;
        _state.ForeColor = Theme.TextDim;
        Controls.Add(tabs);
        Controls.Add(_state);

        _headline.Location = new Point(22, 130);
        _headline.Size = new Size(310, 52);
        _headline.Font = new Font("Segoe UI", 28, FontStyle.Bold);
        _headline.ForeColor = Theme.Text;
        _subhead.Location = new Point(24, 184);
        _subhead.Size = new Size(310, 28);
        _subhead.ForeColor = Theme.TextDim;
        Controls.AddRange([_headline, _subhead]);

        var metricLabels = new[] { L.T("Entrada", "Input"), L.T("Saída", "Output"), L.T("Leitura de cache", "Cache read"), L.T("Gravação de cache", "Cache write"), L.T("Sem preço", "Unpriced") };
        for (var i = 0; i < _metrics.Length; i++)
        {
            var x = 24 + i * 220;
            var caption = new Label { Text = metricLabels[i], Location = new Point(x, 226), Size = new Size(206, 20), ForeColor = Theme.TextDim };
            _metricCaptions[i] = caption;
            _metrics[i] = new Label { Location = new Point(x, 248), Size = new Size(206, 30), Font = new Font("Segoe UI", 15, FontStyle.Bold), ForeColor = Theme.Text };
            Controls.AddRange([caption, _metrics[i]]);
        }

        _chart.Location = new Point(22, 292);
        _chart.Size = new Size(1145, 270);
        _chart.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        Controls.Add(_chart);
        ConfigureDetails();
        _details.Location = new Point(22, 580);
        _details.Size = new Size(1145, 170);
        _details.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
        Controls.Add(_details);
        _limitCards.Location = new Point(22, 130);
        _limitCards.Size = new Size(1145, 620);
        _limitCards.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
        _limitCards.AutoScroll = true;
        _limitCards.FlowDirection = FlowDirection.TopDown;
        _limitCards.WrapContents = false;
        _limitCards.Visible = false;
        Controls.Add(_limitCards);
        Shown += async (_, _) => await LoadLocalAsync();
    }

    internal static int RenderPreview(string path, string view = "cost")
    {
        var dir = Path.GetDirectoryName(Path.GetFullPath(path));
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        var root = Path.Combine(Path.GetTempPath(), "quotadesk-usage-dashboard-preview-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            var connections = new UsageConnectionStore(root);
            var connection = new UsageConnection(Guid.NewGuid().ToString("N"), "claude", "api", "Anthropic API", BillingMode.TokenMetered, true, DateTimeOffset.UtcNow, "Workspace local");
            var subscription = new UsageConnection(Guid.NewGuid().ToString("N"), "claude", "subscription", "Claude assinatura", BillingMode.Subscription, true, DateTimeOffset.UtcNow, "Conta pessoal");
            connections.Save([subscription, connection]);
            var store = new UsageStore(Path.Combine(root, "usage.db"));
            store.InitializeAsync().GetAwaiter().GetResult();
            var now = DateTimeOffset.UtcNow;
            store.UpsertUsageAsync([
                new UsageRecord("preview-1", connection.Id, "claude", now.AddDays(-3), "claude-sonnet", 2_300_000, 180_000, 700_000, 90_000, 4.25m, "USD", UsageCostKind.ProviderReported),
                new UsageRecord("preview-2", connection.Id, "claude", now.AddDays(-1), "claude-opus", 1_100_000, 120_000, 400_000, 50_000, 6.80m, "USD", UsageCostKind.ProviderReported)
            ], CancellationToken.None).GetAwaiter().GetResult();
            store.SaveLimitsAsync(new UsageLimitSnapshot(subscription.Id, "claude", "Conta pessoal",
                [new LimitWindow("Sessão", 54, now.AddHours(2), WindowKind.FiveHour), new LimitWindow("Semanal", 28, now.AddDays(4), WindowKind.Weekly)], now), CancellationToken.None).GetAwaiter().GetResult();
            using var form = new UsageDashboardForm(store, new UsageAggregation(store), connections.Load(), _ => Task.CompletedTask);
            form.SetView(view);
            form.Show();
            Application.DoEvents();
            using var bmp = new Bitmap(form.ClientSize.Width, form.ClientSize.Height);
            form.DrawToBitmap(bmp, new Rectangle(Point.Empty, bmp.Size));
            bmp.Save(path, System.Drawing.Imaging.ImageFormat.Png);
            form.Hide();
            return 0;
        }
        finally { Directory.Delete(root, recursive: true); }
    }

    private void PopulateProviders()
    {
        _provider.Items.Clear();
        _provider.Items.Add(new FilterChoice(L.T("Todos os provedores", "All providers"), null));
        foreach (var item in _connections.Select(c => UsageProviderCatalog.Find(c.ProviderId)).Where(p => p is not null).DistinctBy(p => p!.Id))
            _provider.Items.Add(new FilterChoice(item!.DisplayName, item.Id));
        _provider.DisplayMember = nameof(FilterChoice.Label);
        _provider.SelectedIndex = 0;
        RebuildConnections();
    }

    private void RebuildConnectionsAndLoad() { RebuildConnections(); _ = LoadLocalAsync(); }

    private void RebuildConnections()
    {
        _connection.Items.Clear();
        _connection.Items.Add(new FilterChoice(L.T("Todas as conexões", "All connections"), null));
        var providerId = (_provider.SelectedItem as FilterChoice)?.Id;
        foreach (var item in _connections.Where(c => providerId is null || c.ProviderId == providerId))
            _connection.Items.Add(new FilterChoice(item.DisplayName + " · " + cProviderName(item.ProviderId), item.Id));
        _connection.DisplayMember = nameof(FilterChoice.Label);
        _connection.SelectedIndex = 0;
        static string cProviderName(string id) => UsageProviderCatalog.Find(id)?.DisplayName ?? id;
    }

    private async Task LoadLocalAsync()
    {
        if (!IsHandleCreated || IsDisposed) return;
        var now = DateTimeOffset.UtcNow;
        var span = Ranges[Math.Clamp(_range.SelectedIndex, 0, Ranges.Length - 1)];
        var from = now.Subtract(span);
        var to = now.AddMinutes(1);
        var providerId = (_provider.SelectedItem as FilterChoice)?.Id;
        var connectionId = (_connection.SelectedItem as FilterChoice)?.Id;
        var query = new UsageQuery(from, to, span <= TimeSpan.FromHours(24) ? UsageResolution.Hour : UsageResolution.Day, providerId, connectionId);
        try
        {
            var summary = await _aggregation.GetSummaryAsync(query);
            if (IsDisposed) return;
            RenderSummary(summary);
            var limitQuery = new UsageQuery(now.AddDays(-365), to, UsageResolution.Day, providerId, connectionId);
            var limits = await _store.QueryLimitsAsync(limitQuery);
            RenderLimits(limits);
            _limitCards.Visible = _view == "limits";
            _chart.Visible = _details.Visible = _view != "limits";
            _headline.Visible = _subhead.Visible = _view != "limits";
            _state.Text = _lastUpdated is { } updated
                ? L.T($"Verificado {updated.ToLocalTime():HH:mm}", $"Checked {updated.ToLocalTime():HH:mm}")
                : L.T("Dados locais · atualize para consultar provedores", "Local data · refresh to query providers");
        }
        catch (Exception ex) when (ex is IOException or InvalidDataException or UnauthorizedAccessException)
        {
            _state.Text = L.T("Banco local indisponível", "Local database unavailable");
            _headline.Text = "—";
            _subhead.Text = ex.Message;
        }
    }

    private void RenderSummary(UsageSummary summary)
    {
        _limitCards.Visible = false;
        _chart.Visible = _details.Visible = true;
        if (_view == "cost")
        {
            _headline.Text = FormatCurrency(summary);
            _subhead.Text = summary.ActualCost is null && summary.EstimatedCost is not null
                ? L.T("Sem custo real reportado · estimativas abaixo", "No actual cost reported · estimates below")
                : L.T("Custos por moeda e proveniência", "Costs by currency and provenance");
            SetCostMetrics(summary);
            if (summary.CostTotals.Count == 1)
            {
                var currency = summary.CostTotals[0].Currency;
                var buckets = summary.Buckets.Where(b => b.Currency == currency).OrderBy(b => b.Start).ToArray();
                _chart.Labels = buckets.Select(b => b.Start).ToArray();
                _chart.Series = [
                    new UsageChartSeries(currency + " · " + L.T("real", "actual"), Theme.Orange, buckets.Select(b => b.ActualCost ?? 0).ToArray()),
                    new UsageChartSeries(currency + " · " + L.T("estimado", "estimated"), Color.FromArgb(208, 173, 98), buckets.Select(b => b.EstimatedCost ?? 0).ToArray())
                ];
            }
            else { _chart.Labels = []; _chart.Series = []; }
            RenderBreakdown(summary.Models, costView: true);
        }
        else
        {
            _headline.Text = FormatTokens(summary.InputTokens + summary.OutputTokens + summary.CacheReadTokens + summary.CacheWriteTokens);
            _subhead.Text = L.T("Tokens classificados por tipo", "Tokens grouped by type");
            SetMetrics(summary.InputTokens, summary.OutputTokens, summary.CacheReadTokens, summary.CacheWriteTokens, summary.UnpricedRecords);
            var buckets = summary.Buckets.GroupBy(b => b.Start).OrderBy(g => g.Key).Select(g => new UsageBucket(g.Key,
                g.Sum(b => b.InputTokens), g.Sum(b => b.OutputTokens), g.Sum(b => b.CacheReadTokens), g.Sum(b => b.CacheWriteTokens),
                null, null, null, null, null, g.Sum(b => b.UnpricedRecords))).ToArray();
            _chart.Labels = buckets.Select(b => b.Start).ToArray();
            _chart.Series = [
                new(L.T("Entrada", "Input"), Color.White, buckets.Select(b => (decimal)b.InputTokens).ToArray()),
                new(L.T("Saída", "Output"), Theme.Orange, buckets.Select(b => (decimal)b.OutputTokens).ToArray()),
                new(L.T("Cache lido", "Cache read"), Color.FromArgb(112, 170, 205), buckets.Select(b => (decimal)b.CacheReadTokens).ToArray()),
                new(L.T("Cache gravado", "Cache write"), Color.FromArgb(162, 132, 200), buckets.Select(b => (decimal)b.CacheWriteTokens).ToArray())
            ];
            var tokenModels = summary.Models.GroupBy(row => (row.ProviderId, row.ConnectionId, row.ModelId))
                .Select(group => new UsageBreakdown(group.Key.ProviderId, group.Key.ConnectionId, group.Key.ModelId,
                    group.Sum(x => x.InputTokens), group.Sum(x => x.OutputTokens), group.Sum(x => x.CacheReadTokens), group.Sum(x => x.CacheWriteTokens),
                    null, null, null, null, null, group.Sum(x => x.UnpricedRecords))).ToArray();
            RenderBreakdown(tokenModels, costView: false);
        }
        _chart.Invalidate();
    }

    private void RenderLimits(IReadOnlyList<UsageLimitSnapshot> snapshots)
    {
        _limitCards.Controls.Clear();
        if (_connections.Count == 0)
            _limitCards.Controls.Add(new Label { Text = L.T("Adicione uma conexão para ver seus limites.", "Add a connection to see its limits."), AutoSize = true, ForeColor = Theme.TextDim, Margin = new Padding(12) });
        foreach (var connection in _connections.Where(c => (_provider.SelectedItem as FilterChoice)?.Id is not { } pid || c.ProviderId == pid)
                     .Where(c => (_connection.SelectedItem as FilterChoice)?.Id is not { } cid || c.Id == cid))
        {
            var snapshot = snapshots.FirstOrDefault(x => x.ConnectionId == connection.Id);
            var card = new Panel { Width = Math.Max(820, _limitCards.ClientSize.Width - 28), Height = Math.Max(116, 76 + (snapshot?.Windows.Count ?? 0) * 36), BackColor = Color.FromArgb(17, 17, 19), Margin = new Padding(0, 0, 0, 12), Padding = new Padding(16) };
            var provider = UsageProviderCatalog.Find(connection.ProviderId)?.DisplayName ?? connection.ProviderId;
            var readsLimits = UsageProviderCatalog.FindConnection(connection.ProviderId, connection.OptionId)?.Capabilities.ReadsLimits == true;
            var title = new Label { Text = provider + " · " + connection.DisplayName, Location = new Point(14, 12), AutoSize = true, Font = new Font(Font, FontStyle.Bold), ForeColor = Theme.Text };
            var stateText = snapshot is null
                ? readsLimits ? L.T("Sem leitura local · use Atualizar", "No local reading · use Refresh") : L.T("Esta fonte não fornece dados de limites.", "This source does not provide limit data.")
                : (snapshot.Stale ? L.T("Desatualizado", "Stale") : L.T("Disponível", "Available")) + (snapshot.UnavailableReason is { Length: > 0 } reason ? " · " + reason : "");
            var state = new Label { Text = stateText, Location = new Point(14, 36), Size = new Size(card.Width - 30, 22), ForeColor = snapshot?.Stale == true ? Color.FromArgb(224, 174, 98) : Theme.TextDim };
            card.Controls.AddRange([title, state]);
            if (snapshot is { Windows.Count: > 0 })
            {
                for (var i = 0; i < snapshot.Windows.Count; i++)
                {
                    var window = snapshot.Windows[i];
                    var y = 64 + i * 36;
                    var text = new Label { Text = $"{window.Label} · {window.RemainingPercent}% {L.T("restante", "remaining")}" + (window.ResetsAt is { } reset ? " · " + LimitWindow.Span(reset - DateTimeOffset.Now) : ""), Location = new Point(14, y), Size = new Size(270, 24), ForeColor = Theme.Text };
                    var bar = new Panel { Location = new Point(300, y + 3), Size = new Size(card.Width - 330, 16), BackColor = Color.FromArgb(40, 40, 44) };
                    bar.Controls.Add(new Panel { Dock = DockStyle.Left, Width = (int)(bar.Width * Math.Clamp(window.UsedPercent, 0, 100) / 100), BackColor = window.UsedPercent >= Theme.CriticalAt ? Theme.Red : Theme.Blue });
                    card.Controls.AddRange([text, bar]);
                }
            }
            _limitCards.Controls.Add(card);
        }
    }

    private void RenderBreakdown(IReadOnlyList<UsageBreakdown> rows, bool costView)
    {
        _details.Columns.Clear();
        _details.Rows.Clear();
        _details.BackgroundColor = Theme.Bg;
        _details.BorderStyle = BorderStyle.None;
        _details.EnableHeadersVisualStyles = false;
        _details.ColumnHeadersDefaultCellStyle = new DataGridViewCellStyle { BackColor = Color.FromArgb(24, 24, 28), ForeColor = Theme.TextDim };
        _details.DefaultCellStyle = new DataGridViewCellStyle { BackColor = Theme.Bg, ForeColor = Theme.Text, SelectionBackColor = Color.FromArgb(36, 55, 91), SelectionForeColor = Theme.Text };
        _details.RowHeadersVisible = false;
        _details.AllowUserToAddRows = _details.AllowUserToDeleteRows = false;
        _details.ReadOnly = true;
        _details.AutoSizeColumnsMode = DataGridViewAutoSizeColumnsMode.Fill;
        _details.Columns.Add("Model", L.T("Provider · conexão · modelo", "Provider · connection · model"));
        if (costView)
        {
            _details.Columns.Add("Actual", L.T("Custo real", "Actual cost"));
            _details.Columns.Add("Estimate", L.T("Estimativa", "Estimate"));
            _details.Columns.Add("Fees", L.T("Assinatura", "Subscription"));
            _details.Columns.Add("Credits", L.T("Créditos gastos", "Credits spent"));
        }
        else
        {
            _details.Columns.Add("Input", L.T("Entrada", "Input"));
            _details.Columns.Add("Output", L.T("Saída", "Output"));
            _details.Columns.Add("CacheRead", L.T("Cache lido", "Cache read"));
            _details.Columns.Add("CacheWrite", L.T("Cache gravado", "Cache write"));
        }
        foreach (var row in rows)
        {
            var connection = _connections.FirstOrDefault(c => c.Id == row.ConnectionId);
            var label = (UsageProviderCatalog.Find(row.ProviderId)?.DisplayName ?? row.ProviderId) + " · " + (connection?.DisplayName ?? row.ConnectionId) + " · " + (row.ModelId ?? L.T("sem modelo", "no model"));
            if (costView)
                _details.Rows.Add(label, Money(row.ActualCost, row.Currency), Money(row.EstimatedCost, row.Currency), Money(row.SubscriptionFees, row.Currency), Money(row.CreditSpend, row.Currency));
            else
                _details.Rows.Add(label, FormatTokens(row.InputTokens), FormatTokens(row.OutputTokens), FormatTokens(row.CacheReadTokens), FormatTokens(row.CacheWriteTokens));
        }
        _details.Visible = true;
    }

    private void SetView(string view)
    {
        _view = view;
        var limits = view == "limits";
        _limitCards.Visible = limits;
        _headline.Visible = _subhead.Visible = !limits;
        _chart.Visible = _details.Visible = !limits;
        if (!limits) _ = LoadLocalAsync();
        else _ = LoadLocalAsync();
    }

    private async Task RefreshAsync()
    {
        _refreshButton.Enabled = false;
        _state.Text = L.T("Atualizando conexões ativadas…", "Refreshing enabled connections…");
        try
        {
            await _refresh(CancellationToken.None);
            _lastUpdated = DateTimeOffset.UtcNow;
            _refreshWarning = false;
            _state.Text = L.T("Atualização concluída", "Refresh complete");
        }
        catch (Exception ex) when (ex is IOException or InvalidOperationException or HttpRequestException or UnauthorizedAccessException or TaskCanceledException or System.Text.Json.JsonException)
        {
            _refreshWarning = true;
            _state.Text = L.T("Algumas conexões falharam; leituras locais foram preservadas.", "Some connections failed; local readings were preserved.");
        }
        finally
        {
            _refreshButton.Enabled = true;
            await LoadLocalAsync();
            if (_refreshWarning) _state.Text = L.T("Algumas conexões falharam; leituras locais foram preservadas.", "Some connections failed; local readings were preserved.");
        }
    }

    private void ConfigureDetails()
    {
        _details.RowHeadersVisible = false;
        _details.AllowUserToAddRows = _details.AllowUserToDeleteRows = false;
        _details.ReadOnly = true;
        _details.AutoSizeColumnsMode = DataGridViewAutoSizeColumnsMode.Fill;
    }

    private static void ConfigureFilter(ComboBox combo, string[] items, int selected, int width)
    {
        combo.DropDownStyle = ComboBoxStyle.DropDownList;
        combo.Width = width;
        combo.Height = 32;
        combo.BackColor = Color.FromArgb(24, 24, 28);
        combo.ForeColor = Theme.Text;
        if (items.Length > 0) { combo.Items.AddRange(items); combo.SelectedIndex = selected; }
    }

    private void SetMetrics(long input, long output, long cacheRead, long cacheWrite, long unpriced)
    {
        var labels = new[] { L.T("Entrada", "Input"), L.T("Saída", "Output"), L.T("Leitura de cache", "Cache read"), L.T("Gravação de cache", "Cache write"), L.T("Sem preço", "Unpriced") };
        for (var i = 0; i < labels.Length; i++) _metricCaptions[i].Text = labels[i];
        _metrics[0].Text = FormatTokens(input);
        _metrics[1].Text = FormatTokens(output);
        _metrics[2].Text = FormatTokens(cacheRead);
        _metrics[3].Text = FormatTokens(cacheWrite);
        _metrics[4].Text = unpriced.ToString("N0", L.Culture);
    }

    private void SetCostMetrics(UsageSummary summary)
    {
        var labels = new[] { L.T("Custo real", "Actual cost"), L.T("Estimativa", "Estimate"), L.T("Assinaturas", "Subscriptions"), L.T("Créditos gastos", "Credits spent"), L.T("Sem preço", "Unpriced") };
        var values = new[] { summary.ActualCost, summary.EstimatedCost, summary.SubscriptionFees, summary.CreditSpend };
        for (var i = 0; i < labels.Length; i++) _metricCaptions[i].Text = labels[i];
        for (var i = 0; i < values.Length; i++) _metrics[i].Text = values[i] is { } amount ? Money(amount, summary.CostTotals.Count == 1 ? summary.CostTotals[0].Currency : null) : summary.CostTotals.Count > 1 ? L.T("várias moedas", "multiple currencies") : "—";
        _metrics[4].Text = summary.UnpricedRecords.ToString("N0", L.Culture);
    }

    private string FormatCurrency(UsageSummary summary)
    {
        if (summary.CostTotals.Count == 0) return summary.UnpricedRecords > 0 ? L.T("Sem custo precificado", "No priced cost") : L.T("Sem dados", "No data");
        if (summary.CostTotals.Count > 1) return L.T("Várias moedas", "Multiple currencies");
        var total = summary.CostTotals[0];
        if (total.ActualCost is { } actual) return Money(actual, total.Currency);
        if (total.EstimatedCost is { } estimated) return L.T("Estimado ", "Estimated ") + Money(estimated, total.Currency);
        if (total.SubscriptionFees is { } fees) return Money(fees, total.Currency);
        if (total.CreditSpend is { } credits) return Money(credits, total.Currency);
        return L.T("Sem custo precificado", "No priced cost");
    }

    private static string Money(decimal? amount, string? currency) => amount is null ? "—" : (currency == "USD" ? "US$ " : (currency ?? "") + " ") + amount.Value.ToString("N2", L.Culture);
    private static string FormatTokens(long value) => value >= 1_000_000 ? (value / 1_000_000d).ToString("0.##", L.Culture) + "M" : value >= 1_000 ? (value / 1_000d).ToString("0.#", L.Culture) + "K" : value.ToString("N0", L.Culture);
    private static Button Button(string text, Color color, Action click)
    {
        var button = new Button { Text = text, AutoSize = true, Height = 32, FlatStyle = FlatStyle.Flat, BackColor = color, ForeColor = Theme.Text, Margin = new Padding(0, 0, 8, 0), Padding = new Padding(10, 3, 10, 3) };
        button.FlatAppearance.BorderSize = 0;
        button.Click += (_, _) => click();
        return button;
    }

    private sealed record FilterChoice(string Label, string? Id)
    {
        public override string ToString() => Label;
    }
}

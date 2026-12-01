using System.Drawing;
using System.Windows.Forms;

namespace AIUsageMonitor;

/// <summary>Local manager for independent billing connections and their read-only sources.</summary>
internal sealed class UsageProvidersForm : Form
{
    private readonly IReadOnlyList<UsageProviderDefinition> _providers;
    private readonly UsageConnectionStore _connections;
    private readonly UsageCredentialStore _credentials;
    private readonly Func<UsageConnection, IUsageSource> _createSource;
    private readonly Func<UsageConnection, Task>? _connect;
    private readonly DataGridView _grid = new();
    private readonly List<UsageConnection> _items;
    private readonly Dictionary<string, UsageConnectionStatus> _statuses = new(StringComparer.Ordinal);

    public event Action? ConnectionsChanged;

    public UsageProvidersForm(IReadOnlyList<UsageProviderDefinition> providers, UsageConnectionStore connections,
        Func<UsageConnection, IUsageSource> createSource, UsageCredentialStore? credentials = null,
        Func<UsageConnection, Task>? connect = null)
    {
        _providers = providers;
        _connections = connections;
        _credentials = credentials ?? new UsageCredentialStore();
        _createSource = createSource;
        _connect = connect;
        _items = connections.Load().ToList();
        Text = L.T("Provedores e conexões", "Providers and connections");
        StartPosition = FormStartPosition.CenterScreen;
        MinimumSize = new Size(850, 480);
        ClientSize = new Size(1000, 590);
        BackColor = Theme.Bg;
        ForeColor = Theme.Text;
        Font = new Font("Segoe UI", 10);

        var title = new Label { Text = L.T("Provedores", "Providers"), Font = new Font("Segoe UI", 18, FontStyle.Bold), AutoSize = true, Location = new Point(20, 18), ForeColor = Theme.Text };
        var subtitle = new Label { Text = L.T("Conexões locais. Assinaturas e cobrança por uso podem coexistir.", "Local connections. Subscriptions and usage billing can coexist."), AutoSize = true, Location = new Point(22, 54), ForeColor = Theme.TextDim };
        Controls.AddRange([title, subtitle]);

        _grid.Location = new Point(20, 92);
        _grid.Size = new Size(960, 395);
        _grid.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
        _grid.BackgroundColor = Theme.Bg;
        _grid.GridColor = Color.FromArgb(44, 44, 50);
        _grid.BorderStyle = BorderStyle.None;
        _grid.EnableHeadersVisualStyles = false;
        _grid.ColumnHeadersDefaultCellStyle = new DataGridViewCellStyle { BackColor = Color.FromArgb(24, 24, 28), ForeColor = Theme.TextDim };
        _grid.DefaultCellStyle = new DataGridViewCellStyle { BackColor = Theme.Bg, ForeColor = Theme.Text, SelectionBackColor = Color.FromArgb(36, 55, 91), SelectionForeColor = Theme.Text };
        _grid.RowHeadersVisible = false;
        _grid.AllowUserToAddRows = false;
        _grid.AllowUserToDeleteRows = false;
        _grid.AutoSizeColumnsMode = DataGridViewAutoSizeColumnsMode.Fill;
        _grid.Columns.Add(new DataGridViewCheckBoxColumn { Name = "Enabled", HeaderText = L.T("Ativo", "Enabled"), FillWeight = 45, SortMode = DataGridViewColumnSortMode.NotSortable });
        _grid.Columns.Add(new DataGridViewTextBoxColumn { Name = "Provider", HeaderText = L.T("Provedor", "Provider"), FillWeight = 90, ReadOnly = true, SortMode = DataGridViewColumnSortMode.NotSortable });
        _grid.Columns.Add(new DataGridViewTextBoxColumn { Name = "Name", HeaderText = L.T("Conexão", "Connection"), FillWeight = 105, ReadOnly = true, SortMode = DataGridViewColumnSortMode.NotSortable });
        _grid.Columns.Add(new DataGridViewTextBoxColumn { Name = "Mode", HeaderText = L.T("Cobrança", "Billing"), FillWeight = 75, ReadOnly = true, SortMode = DataGridViewColumnSortMode.NotSortable });
        _grid.Columns.Add(new DataGridViewTextBoxColumn { Name = "Capabilities", HeaderText = L.T("Dados disponíveis", "Available data"), FillWeight = 135, ReadOnly = true, SortMode = DataGridViewColumnSortMode.NotSortable });
        _grid.Columns.Add(new DataGridViewTextBoxColumn { Name = "Status", HeaderText = L.T("Estado", "Status"), FillWeight = 90, ReadOnly = true, SortMode = DataGridViewColumnSortMode.NotSortable });
        _grid.Columns.Add(new DataGridViewTextBoxColumn { Name = "Checked", HeaderText = L.T("Verificado", "Checked"), FillWeight = 70, ReadOnly = true, SortMode = DataGridViewColumnSortMode.NotSortable });
        _grid.CellValueChanged += (_, e) => { if (e.RowIndex >= 0 && e.ColumnIndex == 0) SetEnabled(_grid.Rows[e.RowIndex].Tag as string, _grid.Rows[e.RowIndex].Cells[0].Value is true); };
        _grid.CurrentCellDirtyStateChanged += (_, _) => { if (_grid.IsCurrentCellDirty) _grid.CommitEdit(DataGridViewDataErrorContexts.Commit); };
        Controls.Add(_grid);

        var buttons = new FlowLayoutPanel { Dock = DockStyle.Bottom, Height = 74, Padding = new Padding(18, 14, 18, 10), FlowDirection = FlowDirection.LeftToRight, WrapContents = false, BackColor = Theme.Bg };
        buttons.Controls.Add(Button(L.T("+ Adicionar conexão", "+ Add connection"), Theme.Blue, AddConnection));
        buttons.Controls.Add(Button(L.T("Verificar conexão", "Verify connection"), Color.FromArgb(36, 46, 66), () => _ = VerifySelectedAsync()));
        buttons.Controls.Add(Button(L.T("Conectar", "Connect"), Color.FromArgb(47, 43, 76), () => _ = ConnectSelectedAsync()));
        buttons.Controls.Add(Button(L.T("Editar", "Edit"), Color.FromArgb(36, 46, 66), EditSelected));
        buttons.Controls.Add(Button(L.T("Remover", "Remove"), Color.FromArgb(78, 35, 43), RemoveSelected));
        Controls.Add(buttons);
        RefreshRows();
    }

    internal static int RenderPreview(string path)
    {
        var dir = Path.GetDirectoryName(Path.GetFullPath(path));
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        var root = Path.Combine(Path.GetTempPath(), "quotadesk-provider-preview-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            var store = new UsageConnectionStore(root);
            var at = DateTimeOffset.Parse("2026-11-25T12:00:00Z");
            store.Save([
                new UsageConnection(Guid.NewGuid().ToString("N"), "claude", "subscription", "Claude Pro", BillingMode.Subscription, true, at, "Conta pessoal"),
                new UsageConnection(Guid.NewGuid().ToString("N"), "claude", "api", "Anthropic API", BillingMode.TokenMetered, true, at, "Workspace dev")
            ]);
            using var form = new UsageProvidersForm(UsageProviderCatalog.All, store, c => new UnavailableUsageSource(c));
            form.Show();
            Application.DoEvents();
            form.CreateControl();
            using var bmp = new Bitmap(form.ClientSize.Width, form.ClientSize.Height);
            form.DrawToBitmap(bmp, new Rectangle(Point.Empty, bmp.Size));
            bmp.Save(path, System.Drawing.Imaging.ImageFormat.Png);
            form.Hide();
            return 0;
        }
        finally { Directory.Delete(root, recursive: true); }
    }

    private void RefreshRows()
    {
        _grid.Rows.Clear();
        foreach (var connection in _items)
        {
            var provider = _providers.FirstOrDefault(p => p.Id == connection.ProviderId);
            var option = provider?.Connections.FirstOrDefault(o => o.Id == connection.OptionId);
            var status = _statuses.GetValueOrDefault(connection.Id);
            var data = option is null ? "" : string.Join(", ", new[] {
                option.Capabilities.ReadsLimits ? L.T("limites", "limits") : null,
                option.Capabilities.ReadsTokenUsage ? L.T("tokens", "tokens") : null,
                option.Capabilities.ReadsActualCost ? L.T("custo real", "actual cost") : null,
                option.Capabilities.CanEstimateCost ? L.T("estimativa", "estimate") : null
            }.Where(x => x is not null));
            var index = _grid.Rows.Add(connection.Enabled, provider?.DisplayName ?? connection.ProviderId, connection.DisplayName,
                BillingLabel(connection.BillingMode), data,
                status is null ? L.T("Não verificado", "Not verified") : status.Connected ? L.T("Conectado", "Connected") : status.Message ?? L.T("Indisponível", "Unavailable"),
                status?.CheckedAt.ToLocalTime().ToString("HH:mm") ?? "—");
            _grid.Rows[index].Tag = connection.Id;
        }
    }

    private void AddConnection()
    {
        using var picker = new ProviderPickerForm(_providers);
        if (picker.ShowDialog(this) != DialogResult.OK || picker.Provider is not { } provider) return;
        using var form = new UsageConnectionForm(provider, null);
        if (form.ShowDialog(this) != DialogResult.OK || form.Connection is not { } connection) return;
        if (!CanAddScope(connection, form.Secret)) return;
        _items.Add(connection);
        try
        {
            _connections.Save(_items);
            PersistSecret(connection, form.Secret);
            RefreshRows();
            ConnectionsChanged?.Invoke();
        }
        catch (Exception ex) when (IsStorageError(ex))
        {
            _items.RemoveAll(x => x.Id == connection.Id);
            TrySaveRollback();
            _credentials.Delete(connection.Id);
            ShowStorageError(ex);
        }
    }

    private void EditSelected()
    {
        if (Selected() is not { } old || _providers.FirstOrDefault(p => p.Id == old.ProviderId) is not { } provider) return;
        using var form = new UsageConnectionForm(provider, old);
        if (form.ShowDialog(this) != DialogResult.OK || form.Connection is not { } updated) return;
        var index = _items.FindIndex(x => x.Id == old.Id);
        if (index < 0) return;
        if (!CanAddScope(updated, form.Secret, updated.Id)) return;
        var oldSecret = form.Secret is null ? null : _credentials.Get(updated.Id);
        _items[index] = updated;
        try
        {
            if (form.Secret is not null) PersistSecret(updated, form.Secret);
            _connections.Save(_items);
            RefreshRows();
            ConnectionsChanged?.Invoke();
        }
        catch (Exception ex) when (IsStorageError(ex))
        {
            _items[index] = old;
            TrySaveRollback();
            if (form.Secret is not null)
            {
                if (oldSecret is null) _credentials.Delete(old.Id); else _credentials.Save(old.Id, oldSecret);
            }
            ShowStorageError(ex);
        }
    }

    private void PersistSecret(UsageConnection connection, string? secret)
    {
        if (secret is null) return;
        _credentials.Save(connection.Id, secret);
    }

    private void RemoveSelected()
    {
        if (Selected() is not { } selected) return;
        if (MessageBox.Show(this, L.T($"Remover {selected.DisplayName} e a chave local desta conexão?", $"Remove {selected.DisplayName} and this connection's local key?"),
                Text, MessageBoxButtons.YesNo, MessageBoxIcon.Warning) != DialogResult.Yes) return;
        var index = _items.FindIndex(x => x.Id == selected.Id);
        if (index < 0) return;
        var oldSecret = _credentials.Get(selected.Id);
        _items.RemoveAt(index);
        try
        {
            _connections.Save(_items);
            _credentials.Delete(selected.Id);
            _statuses.Remove(selected.Id);
            RefreshRows();
            ConnectionsChanged?.Invoke();
        }
        catch (Exception ex) when (IsStorageError(ex))
        {
            _items.Insert(index, selected);
            TrySaveRollback();
            if (oldSecret is not null) _credentials.Save(selected.Id, oldSecret);
            ShowStorageError(ex);
        }
    }

    private void SetEnabled(string? id, bool enabled)
    {
        var index = _items.FindIndex(x => x.Id == id);
        if (index < 0 || _items[index].Enabled == enabled) return;
        if (enabled && !CanAddScope(_items[index] with { Enabled = true }, null, _items[index].Id)) return;
        var old = _items[index];
        _items[index] = old with { Enabled = enabled };
        try { _connections.Save(_items); RefreshRows(); ConnectionsChanged?.Invoke(); }
        catch (Exception ex) when (IsStorageError(ex)) { _items[index] = old; RefreshRows(); ShowStorageError(ex); }
    }

    private async Task VerifySelectedAsync()
    {
        if (Selected() is not { } connection) return;
        try
        {
            using var source = _createSource(connection);
            var status = await source.VerifyAsync(CancellationToken.None);
            _statuses[connection.Id] = status;
        }
        catch (Exception ex) when (ex is IOException or InvalidOperationException or UnauthorizedAccessException or System.Security.SecurityException or TimeoutException or TaskCanceledException or System.Data.Common.DbException)
        {
            _statuses[connection.Id] = new UsageConnectionStatus(false, DateTimeOffset.UtcNow, ex.Message);
        }
        RefreshRows();
    }

    private async Task ConnectSelectedAsync()
    {
        if (Selected() is not { } connection || _connect is null) return;
        try { await _connect(connection); }
        catch (Exception ex) when (ex is IOException or InvalidOperationException or UnauthorizedAccessException or System.Security.SecurityException or TimeoutException or TaskCanceledException)
        { MessageBox.Show(this, ex.Message, Text, MessageBoxButtons.OK, MessageBoxIcon.Error); }
    }

    private UsageConnection? Selected() => _grid.CurrentRow?.Tag is string id ? _items.FirstOrDefault(x => x.Id == id) : null;
    private bool CanAddScope(UsageConnection candidate, string? secret, string? replacingId = null)
    {
        if (candidate.ProviderId == "claude" && candidate.OptionId == "api")
        {
            foreach (var existing in _items.Where(x => x.Id != replacingId && x.ProviderId == "claude" && x.OptionId == "api" && x.Enabled && candidate.Enabled))
            {
                var existingKey = _credentials.Get(existing.Id);
                var candidateKey = secret ?? _credentials.Get(candidate.Id);
                var sameKey = !string.IsNullOrEmpty(candidateKey) && candidateKey == existingKey;
                var overlaps = candidate.WorkspaceId is null || existing.WorkspaceId is null ||
                    string.Equals(candidate.WorkspaceId, existing.WorkspaceId, StringComparison.OrdinalIgnoreCase);
                if (overlaps && (sameKey || candidate.WorkspaceId is null || existing.WorkspaceId is null))
                {
                    MessageBox.Show(this, L.T("Conexões Anthropic ativadas não podem consultar workspaces sobrepostos. Informe workspaces distintos ou desative a outra conexão.", "Enabled Anthropic connections cannot query overlapping workspaces. Enter distinct workspace IDs or disable the other connection."), Text, MessageBoxButtons.OK, MessageBoxIcon.Warning);
                    return false;
                }
            }
        }
        var option = UsageProviderCatalog.FindConnection(candidate.ProviderId, candidate.OptionId);
        if (candidate.Enabled && option?.SourceKind == UsageSourceKind.LocalQuota &&
            _items.Any(x => x.Id != replacingId && x.Enabled && x.ProviderId == candidate.ProviderId && x.OptionId == candidate.OptionId))
        {
            MessageBox.Show(this, L.T("Esta fonte lê a conta local atualmente ativa; mantenha apenas uma conexão ativada para ela.", "This source reads the currently active local account; keep only one enabled connection for it."), Text, MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return false;
        }
        return true;
    }
    private void TrySaveRollback() { try { _connections.Save(_items); } catch (Exception ex) when (IsStorageError(ex)) { } }
    private static bool IsStorageError(Exception ex) => ex is IOException or InvalidDataException or UnauthorizedAccessException or System.Security.SecurityException or System.Data.Common.DbException;
    private void ShowStorageError(Exception ex) => MessageBox.Show(this, L.T("Não foi possível salvar a conexão. As alterações foram revertidas. ", "Could not save this connection. Changes were rolled back. ") + ex.Message, Text, MessageBoxButtons.OK, MessageBoxIcon.Error);

    private static string BillingLabel(BillingMode mode) => mode switch
    {
        BillingMode.Subscription => L.T("Assinatura", "Subscription"),
        BillingMode.TokenMetered => L.T("Por tokens", "Token metered"),
        BillingMode.Credits => L.T("Créditos", "Credits"),
        _ => L.T("Outro", "Other")
    };

    private static Button Button(string text, Color color, Action click)
    {
        var button = new Button { Text = text, AutoSize = true, Height = 36, FlatStyle = FlatStyle.Flat, BackColor = color, ForeColor = Theme.Text, Margin = new Padding(0, 0, 8, 0), Padding = new Padding(10, 3, 10, 3) };
        button.FlatAppearance.BorderSize = 0;
        button.Click += (_, _) => click();
        return button;
    }

    private sealed class ProviderPickerForm : Form
    {
        private readonly ComboBox _combo = new() { DropDownStyle = ComboBoxStyle.DropDownList, Dock = DockStyle.Top };
        public UsageProviderDefinition? Provider => _combo.SelectedItem as UsageProviderDefinition;
        public ProviderPickerForm(IReadOnlyList<UsageProviderDefinition> providers)
        {
            Text = L.T("Adicionar provedor", "Add provider");
            StartPosition = FormStartPosition.CenterParent;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            ClientSize = new Size(360, 120);
            BackColor = Theme.Bg;
            _combo.DataSource = providers.ToList();
            _combo.DisplayMember = nameof(UsageProviderDefinition.DisplayName);
            _combo.Location = new Point(16, 18);
            _combo.Width = 328;
            var add = new Button { Text = L.T("Continuar", "Continue"), DialogResult = DialogResult.OK, Location = new Point(244, 62), AutoSize = true };
            Controls.AddRange([_combo, add]);
            AcceptButton = add;
        }
    }
}

/// <summary>Safe placeholder until a documented read-only adapter exists for the selected connection type.</summary>
internal sealed class UnavailableUsageSource : IUsageSource
{
    public UnavailableUsageSource(UsageConnection connection) => Connection = connection;
    public UsageConnection Connection { get; }
    public UsageCapabilities Capabilities => UsageProviderCatalog.Find(Connection.ProviderId)?.Connections.FirstOrDefault(x => x.Id == Connection.OptionId)?.Capabilities ?? new(false, false, false, false);
    public Task<UsageConnectionStatus> VerifyAsync(CancellationToken cancellationToken) =>
        Task.FromResult(new UsageConnectionStatus(false, DateTimeOffset.UtcNow, L.T("Leitor de uso ainda não disponível.", "Usage reader is not available yet.")));
    public Task<IReadOnlyList<UsageRecord>> ReadUsageAsync(DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken) => Task.FromResult<IReadOnlyList<UsageRecord>>([]);
    public Task<UsageLimitSnapshot> ReadLimitsAsync(CancellationToken cancellationToken) =>
        Task.FromResult(new UsageLimitSnapshot(Connection.Id, Connection.ProviderId, Connection.AccountLabel ?? Connection.DisplayName, [], DateTimeOffset.UtcNow, true, L.T("Leitor de uso ainda não disponível.", "Usage reader is not available yet.")));
    public void Dispose() { }
}

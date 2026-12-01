using System.Drawing;
using System.Windows.Forms;

namespace AIUsageMonitor;

/// <summary>Edits one provider connection. Credentials are returned separately and never enter the JSON model.</summary>
internal sealed class UsageConnectionForm : Form
{
    private readonly UsageProviderDefinition _provider;
    private readonly UsageConnection? _existing;
    private readonly ComboBox _option = new();
    private readonly TextBox _name = new();
    private readonly TextBox _account = new();
    private readonly TextBox _workspace = new();
    private readonly TextBox _endpoint = new();
    private readonly TextBox _secret = new();
    private Label? _workspaceLabel;
    private Label? _endpointLabel;
    private Label? _secretLabel;

    public UsageConnection? Connection { get; private set; }
    public string? Secret { get; private set; }

    public UsageConnectionForm(UsageProviderDefinition provider, UsageConnection? existing)
    {
        _provider = provider;
        _existing = existing;
        Text = L.T($"Conexão · {provider.DisplayName}", $"Connection · {provider.DisplayName}");
        StartPosition = FormStartPosition.CenterParent;
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = MinimizeBox = false;
        ShowInTaskbar = false;
        ClientSize = new Size(470, 450);
        BackColor = Theme.Bg;
        ForeColor = Theme.Text;
        Font = new Font("Segoe UI", 10);

        var layout = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(20), ColumnCount = 2, RowCount = 7, BackColor = Theme.Bg };
        layout.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 145));
        layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        for (var i = 0; i < 6; i++) layout.RowStyles.Add(new RowStyle(SizeType.Absolute, 48));
        layout.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        AddField(layout, 0, L.T("Tipo de conexão", "Connection type"), _option);
        AddField(layout, 1, L.T("Nome", "Name"), _name);
        AddField(layout, 2, L.T("Conta", "Account"), _account);
        _workspaceLabel = AddField(layout, 3, L.T("Workspace ID", "Workspace ID"), _workspace);
        _endpointLabel = AddField(layout, 4, L.T("Endpoint", "Endpoint"), _endpoint);
        _secretLabel = AddField(layout, 5, L.T("Chave de API", "API key"), _secret);
        _option.DropDownStyle = ComboBoxStyle.DropDownList;
        _option.DisplayMember = nameof(UsageConnectionOption.DisplayName);
        _option.DataSource = provider.Connections.ToList();
        _option.SelectedItem = provider.Connections.FirstOrDefault(x => x.Id == existing?.OptionId) ?? provider.Connections[0];
        _option.Enabled = existing is null;
        _option.SelectedIndexChanged += (_, _) => UpdateOptionFields();
        foreach (var input in new[] { _name, _account, _workspace, _endpoint, _secret }) Style(input);
        _name.Text = existing?.DisplayName ?? provider.DisplayName;
        _account.Text = existing?.AccountLabel ?? "";
        _workspace.Text = existing?.WorkspaceId ?? "";
        _workspace.PlaceholderText = L.T("Opcional; filtra a organizaÃ§Ã£o", "Optional; filters the organization");
        _endpoint.Text = existing?.Endpoint ?? "";
        _secret.UseSystemPasswordChar = true;
        _secret.PlaceholderText = existing is null ? L.T("Obrigatória quando solicitada", "Required when requested") : L.T("Deixe vazio para manter", "Leave blank to keep current");

        var buttons = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.RightToLeft, WrapContents = false };
        var save = new Button { Text = L.T("Salvar", "Save"), DialogResult = DialogResult.None, AutoSize = true };
        var cancel = new Button { Text = L.T("Cancelar", "Cancel"), DialogResult = DialogResult.Cancel, AutoSize = true };
        save.Click += (_, _) => SaveConnection();
        buttons.Controls.AddRange([save, cancel]);
        layout.Controls.Add(buttons, 0, 6);
        layout.SetColumnSpan(buttons, 2);
        Controls.Add(layout);
        UpdateOptionFields();
        AcceptButton = save;
        CancelButton = cancel;
    }

    private static Label AddField(TableLayoutPanel layout, int row, string caption, Control input)
    {
        var label = new Label { Text = caption, AutoSize = true, Anchor = AnchorStyles.Left, ForeColor = Theme.TextDim };
        layout.Controls.Add(label, 0, row);
        input.Dock = DockStyle.Fill;
        layout.Controls.Add(input, 1, row);
        return label;
    }

    private void UpdateOptionFields()
    {
        var option = _option.SelectedItem as UsageConnectionOption;
        var workspace = option?.Id == "api" && _provider.Id == "claude";
        var credential = option?.RequiresCredential == true;
        _workspace.Visible = _workspaceLabel!.Visible = workspace;
        _endpoint.Visible = _endpointLabel!.Visible = false;
        _secret.Visible = _secretLabel!.Visible = credential;
        _secretLabel.Text = L.T("Chave Admin/Analytics", "Admin/Analytics key");
    }

    private static void Style(TextBox input)
    {
        input.BorderStyle = BorderStyle.FixedSingle;
        input.BackColor = Color.FromArgb(24, 24, 28);
        input.ForeColor = Theme.Text;
    }

    private void SaveConnection()
    {
        var option = _option.SelectedItem as UsageConnectionOption;
        if (option is null || string.IsNullOrWhiteSpace(_name.Text))
        {
            MessageBox.Show(this, L.T("Informe um nome para a conexão.", "Enter a connection name."), Text, MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        if (option.RequiresCredential && _existing is null && string.IsNullOrWhiteSpace(_secret.Text))
        {
            MessageBox.Show(this, L.T("Informe a chave necessária para esta conexão.", "Enter the key required for this connection."), Text, MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        var id = _existing?.Id ?? Guid.NewGuid().ToString("N");
        Connection = new UsageConnection(id, _provider.Id, option.Id, _name.Text.Trim(), option.BillingMode,
            _existing?.Enabled ?? true, _existing?.CreatedAt ?? DateTimeOffset.UtcNow,
            EmptyToNull(_account.Text), EmptyToNull(_workspace.Text), EmptyToNull(_endpoint.Text));
        Secret = string.IsNullOrWhiteSpace(_secret.Text) ? null : _secret.Text;
        DialogResult = DialogResult.OK;
        Close();
    }

    private static string? EmptyToNull(string value) => string.IsNullOrWhiteSpace(value) ? null : value.Trim();
}

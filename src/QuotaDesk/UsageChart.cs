using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace AIUsageMonitor;

internal sealed record UsageChartSeries(string Label, Color Color, IReadOnlyList<decimal> Values);

/// <summary>Small GDI+ chart for already aggregated local series. It never loads providers or reads storage.</summary>
internal sealed class UsageChart : Control
{
    [System.ComponentModel.DesignerSerializationVisibility(System.ComponentModel.DesignerSerializationVisibility.Hidden)]
    public IReadOnlyList<DateTimeOffset> Labels { get; set; } = [];
    [System.ComponentModel.DesignerSerializationVisibility(System.ComponentModel.DesignerSerializationVisibility.Hidden)]
    public IReadOnlyList<UsageChartSeries> Series { get; set; } = [];

    public UsageChart()
    {
        DoubleBuffered = true;
        BackColor = Theme.Bg;
        ForeColor = Theme.TextDim;
        MinimumSize = new Size(280, 180);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        var plot = new RectangleF(48, 12, Math.Max(1, Width - 64), Math.Max(1, Height - 42));
        if (Labels.Count == 0 || Series.Count == 0 || Series.All(x => x.Values.All(v => v == 0)))
        {
            TextRenderer.DrawText(g, L.T("Sem dados para o período", "No data for this range"), Font, ClientRectangle, Theme.TextDim,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
            return;
        }
        var max = Series.SelectMany(x => x.Values).DefaultIfEmpty(0).Max();
        if (max <= 0) max = 1;
        using var grid = new Pen(Color.FromArgb(38, 255, 255, 255), 1);
        using var axis = new SolidBrush(Theme.TextDim);
        using var labelFont = new Font(Font.FontFamily, Math.Max(8, Font.Size - 1));
        for (var i = 0; i < 4; i++)
        {
            var y = plot.Top + plot.Height * i / 3f;
            g.DrawLine(grid, plot.Left, y, plot.Right, y);
            TextRenderer.DrawText(g, (max * (3 - i) / 3m).ToString("0.#"), labelFont,
                new Rectangle(0, (int)y - 8, 42, 16), Theme.TextDim, TextFormatFlags.Right | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
        }
        foreach (var series in Series)
        {
            var count = Math.Min(Labels.Count, series.Values.Count);
            if (count == 0) continue;
            using var pen = new Pen(series.Color, 2.2f) { LineJoin = LineJoin.Round };
            var points = new PointF[count];
            for (var i = 0; i < count; i++)
            {
                var x = count == 1 ? plot.Left + plot.Width / 2 : plot.Left + plot.Width * i / (count - 1f);
                var y = plot.Bottom - (float)(series.Values[i] / max) * plot.Height;
                points[i] = new PointF(x, y);
            }
            if (points.Length > 1) g.DrawLines(pen, points);
            else { using var brush = new SolidBrush(series.Color); g.FillEllipse(brush, points[0].X - 3, points[0].Y - 3, 6, 6); }
        }
        var labelIndices = Labels.Count <= 4 ? Enumerable.Range(0, Labels.Count).ToArray() : new[] { 0, Labels.Count / 2, Labels.Count - 1 };
        var hourly = Labels.Count > 1 && Labels[^1] - Labels[0] < TimeSpan.FromDays(2);
        foreach (var i in labelIndices.Distinct())
        {
            var x = Labels.Count == 1 ? plot.Left + plot.Width / 2 : plot.Left + plot.Width * i / (Labels.Count - 1f);
            TextRenderer.DrawText(g, Labels[i].ToLocalTime().ToString(hourly ? "HH:mm" : L.DayMonth), labelFont,
                new Rectangle((int)x - 34, (int)plot.Bottom + 6, 68, 18), Theme.TextDim, TextFormatFlags.HorizontalCenter | TextFormatFlags.NoPadding);
        }
        var legendX = (int)plot.Left;
        foreach (var item in Series)
        {
            using var brush = new SolidBrush(item.Color);
            g.FillEllipse(brush, legendX, Height - 13, 7, 7);
            var label = item.Label;
            TextRenderer.DrawText(g, label, labelFont, new Point(legendX + 12, Height - 17), Theme.TextDim);
            legendX += (int)TextRenderer.MeasureText(label, labelFont).Width + 30;
        }
    }
}

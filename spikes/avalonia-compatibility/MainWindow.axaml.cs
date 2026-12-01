using System;
using System.Collections.Generic;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Threading;
using System.Threading;

namespace AvaloniaCompatibility;

public partial class MainWindow : Window
{
    private const int FrameWidth = 320;
    private const int FrameHeight = 480;
    private const int TileSize = 16;
    private readonly ushort[] _baseFrame = new ushort[FrameWidth * FrameHeight];
    private readonly ushort[] _previousFrame = new ushort[FrameWidth * FrameHeight];
    private readonly Timer? _turingTimer;
    private int _frame;

    public MainWindow() : this(Environment.GetCommandLineArgs().Contains("--turing-sim")) { }

    public MainWindow(bool simulateTuring)
    {
        InitializeComponent();
        Array.Fill(_baseFrame, (ushort)0x1082);
        for (var y = 70; y < 100; y++)
            for (var x = 16; x < 300; x++) _baseFrame[y * FrameWidth + x] = 0x4208;
        Array.Copy(_baseFrame, _previousFrame, _baseFrame.Length);
        if (simulateTuring) _turingTimer = new Timer(_ => ComposeTuringFrame(), null, 0, 125);
        Closed += (_, _) => _turingTimer?.Dispose();
    }

    private void ComposeTuringFrame()
    {
        var frame = (ushort[])_baseFrame.Clone();
        var x0 = 20 + (_frame * 5 % 270);
        var y0 = 160 + (_frame % 190);
        for (var y = y0; y < y0 + 12; y++)
            for (var x = x0; x < x0 + 12; x++) frame[y * FrameWidth + x] = 0xFFE0;

        var dirtyTiles = 0;
        for (var ty = 0; ty < FrameHeight / TileSize; ty++)
        for (var tx = 0; tx < FrameWidth / TileSize; tx++)
        {
            var changed = false;
            for (var y = 0; y < TileSize && !changed; y++)
            {
                var start = (ty * TileSize + y) * FrameWidth + tx * TileSize;
                for (var x = 0; x < TileSize; x++)
                    if (frame[start + x] != _previousFrame[start + x]) { changed = true; break; }
            }
            if (changed) dirtyTiles++;
        }
        Array.Copy(frame, _previousFrame, frame.Length);
        var count = ++_frame;
        Dispatcher.UIThread.Post(() => FrameStats.Text = $"Turing 8 Hz · {dirtyTiles} tiles · {dirtyTiles * TileSize * TileSize * 2} bytes · {count} quadros");
    }
}

internal sealed class CostChart : Control
{
    public override void Render(DrawingContext context)
    {
        base.Render(context);
        var bounds = Bounds;
        var grid = new Pen(new SolidColorBrush(Color.Parse("#24252A")), 1);
        for (var i = 1; i < 4; i++)
            context.DrawLine(grid, new Point(0, bounds.Height * i / 4), new Point(bounds.Width, bounds.Height * i / 4));
        var pen = new Pen(new SolidColorBrush(Color.Parse("#EE7C4E")), 2);
        var points = new List<Point>();
        for (var x = 0; x <= (int)bounds.Width; x += 8)
            points.Add(new Point(x, bounds.Height * .88 - Math.Abs(Math.Sin(x / 39d) * Math.Sin(x / 17d) * bounds.Height * .7)));
        for (var i = 1; i < points.Count; i++) context.DrawLine(pen, points[i - 1], points[i]);
    }
}

internal sealed class TuringPreview : Control
{
    public override void Render(DrawingContext context)
    {
        base.Render(context);
        context.DrawRectangle(new SolidColorBrush(Color.Parse("#101820")), null, Bounds);
        context.DrawRectangle(new SolidColorBrush(Color.Parse("#633524")), null, new Rect(8, 24, Bounds.Width - 16, 14));
        context.DrawRectangle(new SolidColorBrush(Color.Parse("#FFC928")), null, new Rect(12, 64, 40, 14));
        context.DrawRectangle(null, new Pen(new SolidColorBrush(Color.Parse("#60646E")), 1), Bounds);
    }
}

internal sealed class UsageGauge : Control
{
    public override void Render(DrawingContext context)
    {
        base.Render(context);

        var bounds = new Rect(Bounds.Size);
        var track = new SolidColorBrush(Color.Parse("#242B3A"));
        var fill = new SolidColorBrush(Color.Parse("#7057D9"));
        var marker = new SolidColorBrush(Color.Parse("#F2F4F8"));
        var radius = bounds.Height / 2;

        context.DrawRectangle(track, null, bounds, radius, radius);
        context.DrawRectangle(fill, null, new Rect(0, 0, bounds.Width * 0.62, bounds.Height), radius, radius);
        context.DrawRectangle(marker, null, new Rect(bounds.Width * 0.78, 3, 2, bounds.Height - 6));
    }
}

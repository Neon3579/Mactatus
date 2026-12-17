using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Media;
using Mactatus.Core.Metrics;

namespace Mactatus.App.UI;

/// <summary>
/// 상태 색을 그대로 보여주는 둥근 막대. Fluent ProgressBar는 창이 비활성이면 색이 바래고 높이가 3픽셀이라 직접 그린다.
/// </summary>
internal sealed class FractionBar : FrameworkElement
{
    public static readonly DependencyProperty FractionProperty = DependencyProperty.Register(
        nameof(Fraction), typeof(double), typeof(FractionBar), new FrameworkPropertyMetadata(0.0, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty FillProperty = DependencyProperty.Register(
        nameof(Fill), typeof(Brush), typeof(FractionBar), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty TrackProperty = DependencyProperty.Register(
        nameof(Track), typeof(Brush), typeof(FractionBar), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty TrackStrokeProperty = DependencyProperty.Register(
        nameof(TrackStroke), typeof(Brush), typeof(FractionBar), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public FractionBar()
    {
        Height = 6;
        SnapsToDevicePixels = true;
        SetResourceReference(TrackProperty, Theme.Track);
        SetResourceReference(TrackStrokeProperty, Theme.TrackStroke);
        SetResourceReference(FillProperty, Theme.Success);
    }

    /// <summary>같은 내용을 글자로 이미 보여주므로 화면 읽기 프로그램에서는 건너뛴다.</summary>
    protected override AutomationPeer? OnCreateAutomationPeer() => null;

    public double Fraction
    {
        get => (double)GetValue(FractionProperty);
        set => SetValue(FractionProperty, value);
    }

    public Brush? Fill
    {
        get => (Brush?)GetValue(FillProperty);
        set => SetValue(FillProperty, value);
    }

    public Brush? Track
    {
        get => (Brush?)GetValue(TrackProperty);
        set => SetValue(TrackProperty, value);
    }

    public Brush? TrackStroke
    {
        get => (Brush?)GetValue(TrackStrokeProperty);
        set => SetValue(TrackStrokeProperty, value);
    }

    /// <summary>값과 상태 색을 함께 바꾼다.</summary>
    public void Show(double fraction, string fillKey)
    {
        Fraction = fraction;
        SetResourceReference(FillProperty, fillKey);
    }

    protected override void OnRender(DrawingContext context)
    {
        var width = ActualWidth;
        var height = ActualHeight;
        if (width <= 0 || height <= 0) return;
        var radius = height / 2;
        if (Theme.TrackOutline(TrackStroke) is { } outline)
            context.DrawRoundedRectangle(Track, outline, new Rect(0.5, 0.5, width - 1, height - 1), radius - 0.5, radius - 0.5);
        else
            context.DrawRoundedRectangle(Track, null, new Rect(0, 0, width, height), radius, radius);
        var fraction = double.IsNaN(Fraction) ? 0 : Math.Clamp(Fraction, 0, 1);
        if (fraction <= 0) return;
        // 아주 작은 값도 점으로는 보이게 한다
        var filled = Math.Min(width, Math.Max(width * fraction, height));
        context.DrawRoundedRectangle(Fill, null, new Rect(0, 0, filled, height), radius, radius);
    }
}

/// <summary>최근 값 그래프(선 + 옅은 면). Maximum이 NaN이면 가장 큰 값에 맞춘다(네트워크 속도).</summary>
internal sealed class Sparkline : FrameworkElement
{
    public static readonly DependencyProperty ValuesProperty = DependencyProperty.Register(
        nameof(Values), typeof(IReadOnlyList<double>), typeof(Sparkline), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty StrokeProperty = DependencyProperty.Register(
        nameof(Stroke), typeof(Brush), typeof(Sparkline), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty BaselineProperty = DependencyProperty.Register(
        nameof(Baseline), typeof(Brush), typeof(Sparkline), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public Sparkline()
    {
        Height = 30;
        SetResourceReference(StrokeProperty, Theme.Success);
        SetResourceReference(BaselineProperty, Theme.Divider);
    }

    /// <summary>그래프는 장식이다(값은 글자로 보여준다).</summary>
    protected override AutomationPeer? OnCreateAutomationPeer() => null;

    public IReadOnlyList<double>? Values
    {
        get => (IReadOnlyList<double>?)GetValue(ValuesProperty);
        set => SetValue(ValuesProperty, value);
    }

    public Brush? Stroke
    {
        get => (Brush?)GetValue(StrokeProperty);
        set => SetValue(StrokeProperty, value);
    }

    public Brush? Baseline
    {
        get => (Brush?)GetValue(BaselineProperty);
        set => SetValue(BaselineProperty, value);
    }

    /// <summary>0~1 값이면 1, 속도처럼 범위가 없으면 NaN.</summary>
    public double Maximum { get; set; } = 1;

    public void Show(IReadOnlyList<double> values, string strokeKey)
    {
        Values = values.ToArray();
        SetResourceReference(StrokeProperty, strokeKey);
    }

    protected override void OnRender(DrawingContext context)
    {
        var width = ActualWidth;
        var height = ActualHeight;
        if (width <= 0 || height <= 0) return;
        var line = new Pen(Baseline, 1);
        context.DrawLine(line, new Point(0, height - 0.5), new Point(width, height - 0.5));

        var values = Values;
        if (values is null || values.Count < 2) return;
        var maximum = double.IsNaN(Maximum) ? Math.Max(values.Max(), 1) : Maximum;
        // 오른쪽 끝이 가장 최근 값. 칸은 60개 기준으로 나눠 처음에는 오른쪽부터 채운다
        var slots = Math.Max(values.Count, MetricsHistory.Capacity) - 1;
        var step = width / slots;
        var start = width - step * (values.Count - 1);
        var points = new Point[values.Count];
        for (var index = 0; index < values.Count; index++)
        {
            var value = double.IsNaN(values[index]) ? 0 : Math.Clamp(values[index] / maximum, 0, 1);
            points[index] = new Point(start + step * index, (height - 1.5) * (1 - value) + 0.75);
        }

        var area = new StreamGeometry();
        using (var path = area.Open())
        {
            path.BeginFigure(new Point(points[0].X, height), isFilled: true, isClosed: true);
            path.PolyLineTo(points, isStroked: false, isSmoothJoin: false);
            path.LineTo(new Point(points[^1].X, height), isStroked: false, isSmoothJoin: false);
        }
        area.Freeze();
        context.PushOpacity(0.2);
        context.DrawGeometry(Stroke, null, area);
        context.Pop();

        var stroke = new StreamGeometry();
        using (var path = stroke.Open())
        {
            path.BeginFigure(points[0], isFilled: false, isClosed: false);
            path.PolyLineTo(points.Skip(1).ToList(), isStroked: true, isSmoothJoin: true);
        }
        stroke.Freeze();
        context.DrawGeometry(null, new Pen(Stroke, 1.5) { LineJoin = PenLineJoin.Round }, stroke);
    }
}

/// <summary>논리 프로세서별 세로 막대. 하이브리드 CPU면 효율 코어와 성능 코어를 나눠 보여준다.</summary>
internal sealed class CoreBars : FrameworkElement
{
    private const double BarHeight = 22;
    private const double LabelGap = 3;
    private const double GroupGap = 12;

    public static readonly DependencyProperty TrackProperty = DependencyProperty.Register(
        nameof(Track), typeof(Brush), typeof(CoreBars), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty TrackStrokeProperty = DependencyProperty.Register(
        nameof(TrackStroke), typeof(Brush), typeof(CoreBars), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty LabelProperty = DependencyProperty.Register(
        nameof(Label), typeof(Brush), typeof(CoreBars), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    // 상태 색 세 가지(막대마다 다르다)
    public static readonly DependencyProperty SuccessProperty = DependencyProperty.Register(
        nameof(Success), typeof(Brush), typeof(CoreBars), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty CautionProperty = DependencyProperty.Register(
        nameof(Caution), typeof(Brush), typeof(CoreBars), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty CriticalProperty = DependencyProperty.Register(
        nameof(Critical), typeof(Brush), typeof(CoreBars), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    private static readonly Typeface LabelFace = new(Theme.TextFont, FontStyles.Normal, FontWeights.Normal, FontStretches.Normal);

    private IReadOnlyList<CoreReading> cores = [];

    public CoreBars()
    {
        SetResourceReference(TrackProperty, Theme.Track);
        SetResourceReference(TrackStrokeProperty, Theme.TrackStroke);
        SetResourceReference(LabelProperty, Theme.TextSecondary);
        SetResourceReference(SuccessProperty, Theme.Success);
        SetResourceReference(CautionProperty, Theme.Caution);
        SetResourceReference(CriticalProperty, Theme.Critical);
        AutomationProperties.SetName(this, "코어별 사용률");
    }

    public Brush? Track { get => (Brush?)GetValue(TrackProperty); set => SetValue(TrackProperty, value); }
    public Brush? TrackStroke { get => (Brush?)GetValue(TrackStrokeProperty); set => SetValue(TrackStrokeProperty, value); }
    public Brush? Label { get => (Brush?)GetValue(LabelProperty); set => SetValue(LabelProperty, value); }
    public Brush? Success { get => (Brush?)GetValue(SuccessProperty); set => SetValue(SuccessProperty, value); }
    public Brush? Caution { get => (Brush?)GetValue(CautionProperty); set => SetValue(CautionProperty, value); }
    public Brush? Critical { get => (Brush?)GetValue(CriticalProperty); set => SetValue(CriticalProperty, value); }

    public IReadOnlyList<CoreReading> Cores
    {
        get => cores;
        set
        {
            cores = value;
            InvalidateVisual();
        }
    }

    private List<(string Name, List<CoreReading> Cores)> Groups() =>
        new[]
        {
            ("효율 코어", cores.Where(core => core.Kind == CoreKind.Efficiency).ToList()),
            ("성능 코어", cores.Where(core => core.Kind == CoreKind.Performance).ToList()),
            ("코어", cores.Where(core => core.Kind == CoreKind.Unknown).ToList()),
        }.Where(group => group.Item2.Count > 0).ToList();

    protected override Size MeasureOverride(Size availableSize)
    {
        var width = double.IsInfinity(availableSize.Width) ? 300 : availableSize.Width;
        return new Size(width, BarHeight + LabelGap + Theme.Caption * 1.4);
    }

    protected override void OnRender(DrawingContext context)
    {
        var groups = Groups();
        if (groups.Count == 0 || ActualWidth <= 0) return;
        var total = groups.Sum(group => group.Cores.Count);
        var available = ActualWidth - GroupGap * (groups.Count - 1);
        // 코어가 많으면 막대를 좁히고 간격도 줄인다
        var gap = 3.0;
        var barWidth = (available - gap * (total - groups.Count)) / total;
        if (barWidth < 4)
        {
            gap = 1;
            barWidth = (available - gap * (total - groups.Count)) / total;
        }
        barWidth = Math.Clamp(barWidth, 1, 10);
        var pixelsPerDip = VisualTreeHelper.GetDpi(this).PixelsPerDip;
        var outline = Theme.TrackOutline(TrackStroke);

        var x = 0.0;
        foreach (var (name, groupCores) in groups)
        {
            var groupStart = x;
            foreach (var core in groupCores)
            {
                var bar = new Rect(x, 0, barWidth, BarHeight);
                if (outline is not null && barWidth > 2)
                    context.DrawRoundedRectangle(Track, outline, new Rect(x + 0.5, 0.5, barWidth - 1, BarHeight - 1), 1.5, 1.5);
                else
                    context.DrawRoundedRectangle(Track, null, bar, 2, 2);
                var usage = Math.Clamp(core.Usage, 0, 1);
                if (usage > 0.01)
                {
                    var filled = Math.Max(BarHeight * usage, 2);
                    var brush = usage >= 0.9 ? Critical : usage >= 0.7 ? Caution : Success;
                    context.DrawRoundedRectangle(brush, null, new Rect(x, BarHeight - filled, barWidth, filled), 2, 2);
                }
                x += barWidth + gap;
            }
            x -= gap;
            var label = new FormattedText($"{name} {groupCores.Count}개", CultureInfo.CurrentUICulture, FlowDirection.LeftToRight,
                LabelFace, Theme.Caption - 1, Label ?? Brushes.Gray, pixelsPerDip);
            if (label.Width <= Math.Max(x - groupStart, 0) + GroupGap || groups.Count == 1)
                context.DrawText(label, new Point(groupStart, BarHeight + LabelGap));
            x += GroupGap;
        }
    }
}

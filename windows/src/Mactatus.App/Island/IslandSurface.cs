using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using Mactatus.Core.Island;

namespace Mactatus.App.Island;

/// <summary>
/// 아일랜드의 검은 모양과 그 안의 내용. 모양 크기(<see cref="ShapeWidth"/>·<see cref="ShapeHeight"/>)만 애니메이션하고,
/// 내용은 목표 크기로 한 번만 배치해서 모양이 자라며 드러나게 한다(맥 노치와 같은 방식, 매 프레임 레이아웃을 다시 하지 않는다).
/// 모양 밖은 아무것도 그리지 않아서 창이 투명하고 클릭이 아래 창으로 간다.
/// </summary>
internal sealed class IslandSurface : FrameworkElement
{
    public static readonly DependencyProperty ShapeWidthProperty = DependencyProperty.Register(
        nameof(ShapeWidth), typeof(double), typeof(IslandSurface),
        new FrameworkPropertyMetadata(IslandLayout.CompactMinWidth, FrameworkPropertyMetadataOptions.AffectsRender, OnShapeChanged));

    public static readonly DependencyProperty ShapeHeightProperty = DependencyProperty.Register(
        nameof(ShapeHeight), typeof(double), typeof(IslandSurface),
        new FrameworkPropertyMetadata(IslandLayout.CompactHeight, FrameworkPropertyMetadataOptions.AffectsRender, OnShapeChanged));

    public static readonly DependencyProperty FillProperty = DependencyProperty.Register(
        nameof(Fill), typeof(Brush), typeof(IslandSurface), new FrameworkPropertyMetadata(Brushes.Black, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty StrokeProperty = DependencyProperty.Register(
        nameof(Stroke), typeof(Brush), typeof(IslandSurface), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    private readonly RectangleGeometry clip = new();
    private readonly Stage stage;

    public IslandSurface()
    {
        Width = IslandLayout.WindowWidth;
        Height = IslandLayout.WindowHeight;
        stage = new Stage(this) { Clip = clip };
        stage.Children.Add(CompactHost);
        stage.Children.Add(ExpandedHost);
        AddVisualChild(stage);
        AddLogicalChild(stage);
        UpdateClip();
    }

    /// <summary>미니 내용이 들어가는 곳(가운데 위).</summary>
    public Grid CompactHost { get; } = new() { ClipToBounds = false };

    /// <summary>펼친 내용이 들어가는 곳.</summary>
    public Border ExpandedHost { get; } = new() { Visibility = Visibility.Collapsed };

    /// <summary>미니 모양 폭(애니메이션 목표). 내용의 배치 기준.</summary>
    public double CompactTargetWidth { get; private set; } = IslandLayout.CompactMinWidth;

    /// <summary>펼친 모양 높이(애니메이션 목표).</summary>
    public double ExpandedTargetHeight { get; private set; } = IslandLayout.ExpandedMinHeight;

    /// <summary>내용 크기가 바뀌어 모양 목표를 다시 정해야 함(레이아웃 뒤에 부른다).</summary>
    public event Action? ContentSizeChanged;

    public double ShapeWidth
    {
        get => (double)GetValue(ShapeWidthProperty);
        set => SetValue(ShapeWidthProperty, value);
    }

    public double ShapeHeight
    {
        get => (double)GetValue(ShapeHeightProperty);
        set => SetValue(ShapeHeightProperty, value);
    }

    public Brush? Fill
    {
        get => (Brush?)GetValue(FillProperty);
        set => SetValue(FillProperty, value);
    }

    public Brush? Stroke
    {
        get => (Brush?)GetValue(StrokeProperty);
        set => SetValue(StrokeProperty, value);
    }

    /// <summary>지금 보이는 모양(창 안 좌표).</summary>
    public Rect ShapeRect => ShapeBounds(ShapeWidth, ShapeHeight);

    private Rect ShapeBounds(double width, double height) =>
        new((Width - width) / 2, IslandLayout.TopGap, Math.Max(width, 0), Math.Max(height, 0));

    /// <summary>미니 내용의 바람직한 폭(여백 포함).</summary>
    public double CompactDesiredWidth()
    {
        var content = CompactHost.Children.Count == 0 ? null : CompactHost.Children[^1];
        if (content is null) return IslandLayout.CompactMinWidth;
        content.Measure(new Size(IslandLayout.CompactMaxWidth, IslandLayout.CompactHeight));
        return IslandLayout.CompactWidth(content.DesiredSize.Width + Padding * 2);
    }

    /// <summary>펼친 내용의 바람직한 높이.</summary>
    public double ExpandedDesiredHeight()
    {
        if (ExpandedHost.Child is not UIElement content) return IslandLayout.ExpandedMinHeight;
        content.Measure(new Size(IslandLayout.ExpandedWidth, double.PositiveInfinity));
        return IslandLayout.ExpandedHeight(content.DesiredSize.Height);
    }

    /// <summary>미니 내용 둘레 여백.</summary>
    public const double Padding = 14;

    /// <summary>내용 배치 기준을 바꾼다(모양 애니메이션과 따로).</summary>
    public void SetTargets(double compactWidth, double expandedHeight)
    {
        if (Math.Abs(compactWidth - CompactTargetWidth) < 0.5 && Math.Abs(expandedHeight - ExpandedTargetHeight) < 0.5) return;
        CompactTargetWidth = compactWidth;
        ExpandedTargetHeight = expandedHeight;
        stage.InvalidateArrange();
    }

    private static void OnShapeChanged(DependencyObject sender, DependencyPropertyChangedEventArgs e) => ((IslandSurface)sender).UpdateClip();

    private void UpdateClip()
    {
        var rect = ShapeRect;
        var radius = IslandLayout.Radius(rect.Height);
        clip.Rect = rect;
        clip.RadiusX = radius;
        clip.RadiusY = radius;
    }

    protected override int VisualChildrenCount => 1;

    protected override Visual GetVisualChild(int index) => index == 0 ? stage : throw new ArgumentOutOfRangeException(nameof(index));

    protected override System.Collections.IEnumerator LogicalChildren => new[] { stage }.GetEnumerator();

    protected override Size MeasureOverride(Size availableSize)
    {
        stage.Measure(new Size(Width, Height));
        return new Size(Width, Height);
    }

    protected override Size ArrangeOverride(Size finalSize)
    {
        stage.Arrange(new Rect(0, 0, Width, Height));
        return finalSize;
    }

    protected override void OnRender(DrawingContext context)
    {
        var rect = ShapeRect;
        if (rect.Width <= 0 || rect.Height <= 0) return;
        var radius = IslandLayout.Radius(rect.Height);
        context.DrawRoundedRectangle(Fill, null, rect, radius, radius);
        if (Stroke is { } stroke)
        {
            // 어두운 바탕에서도 모양이 보이게 안쪽에 가는 선
            var inner = new Rect(rect.X + 0.5, rect.Y + 0.5, Math.Max(rect.Width - 1, 0), Math.Max(rect.Height - 1, 0));
            context.DrawRoundedRectangle(null, new Pen(stroke, 1), inner, Math.Max(radius - 0.5, 0), Math.Max(radius - 0.5, 0));
        }
    }

    /// <summary>모양 안에서만 마우스를 받는다(모서리 바깥 투명한 곳은 아래 창으로).</summary>
    protected override HitTestResult? HitTestCore(PointHitTestParameters hitTestParameters)
    {
        var rect = ShapeRect;
        var radius = IslandLayout.Radius(rect.Height);
        var geometry = new RectangleGeometry(rect, radius, radius);
        return geometry.FillContains(hitTestParameters.HitPoint) ? new PointHitTestResult(this, hitTestParameters.HitPoint) : null;
    }

    /// <summary>미니·펼침 내용을 목표 크기로 배치하는 판.</summary>
    private sealed class Stage(IslandSurface owner) : Panel
    {
        private Size measuredCompact;
        private double measuredExpanded = double.NaN;

        protected override Size MeasureOverride(Size availableSize)
        {
            owner.CompactHost.Measure(new Size(IslandLayout.CompactMaxWidth, IslandLayout.CompactHeight));
            owner.ExpandedHost.Measure(new Size(IslandLayout.ExpandedWidth, double.PositiveInfinity));
            var compact = owner.CompactHost.DesiredSize;
            var expanded = owner.ExpandedHost.DesiredSize.Height;
            if (Math.Abs(compact.Width - measuredCompact.Width) > 0.5 || Math.Abs(expanded - measuredExpanded) > 0.5)
            {
                measuredCompact = compact;
                measuredExpanded = expanded;
                // 레이아웃 도중에 애니메이션을 시작하지 않게 미룬다
                Dispatcher.BeginInvoke(() => owner.ContentSizeChanged?.Invoke(), System.Windows.Threading.DispatcherPriority.Render);
            }
            return availableSize;
        }

        protected override Size ArrangeOverride(Size finalSize)
        {
            var center = owner.Width / 2;
            var compactWidth = owner.CompactTargetWidth;
            owner.CompactHost.Arrange(new Rect(center - compactWidth / 2 + Padding, IslandLayout.TopGap, Math.Max(compactWidth - Padding * 2, 0), IslandLayout.CompactHeight));
            owner.ExpandedHost.Arrange(new Rect(center - IslandLayout.ExpandedWidth / 2, IslandLayout.TopGap, IslandLayout.ExpandedWidth, owner.ExpandedTargetHeight));
            return finalSize;
        }

        // 모양 안의 빈 곳도 마우스를 받게(배경이 없으면 판 자체는 클릭을 받지 않는다)
        protected override HitTestResult? HitTestCore(PointHitTestParameters hitTestParameters) => null;
    }
}

/// <summary>
/// 용수철처럼 살짝 넘쳤다가 멈추는 움직임(SwiftUI spring(response: 0.36, dampingFraction: 0.82)과 같은 식).
/// 애니메이션 길이를 정규화 시간 0~1로 보고 계산한다.
/// </summary>
internal sealed class SpringEase : EasingFunctionBase
{
    public double Response { get; init; } = 0.36;
    public double Damping { get; init; } = 0.82;

    /// <summary>애니메이션 전체 길이(초). 정규화 시간을 실제 시간으로 바꿀 때 쓴다.</summary>
    public double Seconds { get; init; } = 0.5;

    public SpringEase() => EasingMode = EasingMode.EaseIn;

    protected override double EaseInCore(double normalizedTime)
    {
        if (normalizedTime >= 1) return 1;
        if (normalizedTime <= 0) return 0;
        var t = normalizedTime * Seconds;
        var omega = 2 * Math.PI / Response;
        var zeta = Math.Clamp(Damping, 0.05, 0.99);
        var omegaD = omega * Math.Sqrt(1 - zeta * zeta);
        var decay = Math.Exp(-zeta * omega * t);
        return 1 - decay * (Math.Cos(omegaD * t) + zeta * omega / omegaD * Math.Sin(omegaD * t));
    }

    protected override Freezable CreateInstanceCore() => new SpringEase { Response = Response, Damping = Damping, Seconds = Seconds };
}

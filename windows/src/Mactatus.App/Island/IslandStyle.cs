using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Mactatus.App.UI;

namespace Mactatus.App.Island;

/// <summary>
/// 아일랜드 안에서 쓰는 모양. 아일랜드 창은 항상 어두운 테마라 Fluent 리소스가 어두운 값(흰 글자)으로 풀린다.
/// 바탕은 맥 노치처럼 순수 검정(디자인 규칙의 예외), 고대비에서는 시스템 창 색.
/// </summary>
internal static class IslandStyle
{
    // Segoe Fluent Icons(그려 보고 고름)
    public const string GlyphUsage = "";
    public const string GlyphSystem = "";
    public const string GlyphMusic = "";
    public const string GlyphPlay = "";
    public const string GlyphPause = "";
    public const string GlyphPrevious = "";
    public const string GlyphNext = "";
    public const string GlyphDownload = "";
    public const string GlyphTray = "";
    public const string GlyphScreenshot = "";
    public const string GlyphClipboard = "";
    public const string GlyphBluetooth = "";
    public const string GlyphFolder = "";
    public const string GlyphOpen = "";
    public const string GlyphCopy = "";
    public const string GlyphEdit = "";
    public const string GlyphDelete = "";
    public const string GlyphPin = "";
    public const string GlyphUnpin = "";
    public const string GlyphSearch = "";
    public const string GlyphClear = "";
    public const string GlyphDocument = "";
    public const string GlyphPicture = "";
    public const string GlyphCharging = "";
    public const string GlyphBattery = "";
    public const string GlyphBatteryLow = "";
    public const string GlyphLeaf = "";
    public const string GlyphHeadphones = "";
    public const string GlyphSpeaker = "";
    public const string GlyphKeyboard = "";
    public const string GlyphMouse = "";
    public const string GlyphGamepad = "";
    public const string GlyphPhone = "";
    public const string GlyphComputer = "";
    public const string GlyphCheck = "\uE73E";
    public const string GlyphVolume0 = "\uE992";
    public const string GlyphVolume1 = "\uE993";
    public const string GlyphVolume2 = "\uE994";
    public const string GlyphVolume3 = "\uE995";
    public const string GlyphMute = "\uE74F";

    /// <summary>Caps Lock 기호(⇪, Segoe UI에 있음).</summary>
    public const string CapsLockSymbol = "⇪";

    private const string SubtleTemplate = """
        <ControlTemplate TargetType="{0}"
            xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
            xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
          <Border x:Name="Chrome" Background="Transparent" CornerRadius="6" Padding="{{TemplateBinding Padding}}" SnapsToDevicePixels="True">
            <ContentPresenter HorizontalAlignment="{{TemplateBinding HorizontalContentAlignment}}" VerticalAlignment="{{TemplateBinding VerticalContentAlignment}}" />
          </Border>
          <ControlTemplate.Triggers>
            <Trigger Property="IsMouseOver" Value="True">
              <Setter TargetName="Chrome" Property="Background" Value="{{DynamicResource SubtleFillColorSecondaryBrush}}" />
            </Trigger>
            <Trigger Property="IsPressed" Value="True">
              <Setter TargetName="Chrome" Property="Background" Value="{{DynamicResource SubtleFillColorTertiaryBrush}}" />
            </Trigger>
            {1}
            <Trigger Property="IsEnabled" Value="False">
              <Setter TargetName="Chrome" Property="Opacity" Value="0.4" />
            </Trigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
        """;

    private const string CheckedTrigger = """
        <Trigger Property="IsChecked" Value="True">
          <Setter TargetName="Chrome" Property="Background" Value="{DynamicResource SubtleFillColorSecondaryBrush}" />
        </Trigger>
        """;

    private static readonly Lazy<ControlTemplate> ButtonTemplate = new(() =>
        (ControlTemplate)XamlReader.Parse(string.Format(CultureInfo.InvariantCulture, SubtleTemplate, "Button", "")));

    private static readonly Lazy<ControlTemplate> TabTemplate = new(() =>
        (ControlTemplate)XamlReader.Parse(string.Format(CultureInfo.InvariantCulture, SubtleTemplate, "RadioButton", CheckedTrigger)));

    /// <summary>
    /// 바탕 없는 버튼(마우스를 올리면 옅게 칠해짐). 고대비에서는 Fluent 기본 버튼을 그대로 쓴다(테두리가 보여야 한다).
    /// </summary>
    public static Button SubtleButton(object content, string name, RoutedEventHandler click, double width = double.NaN, double height = 32)
    {
        var button = new Button
        {
            Content = content,
            ToolTip = name,
            Width = width,
            Height = height,
            MinWidth = 0,
            MinHeight = 0,
            Padding = new Thickness(6, 0, 6, 0),
            HorizontalContentAlignment = HorizontalAlignment.Center,
            VerticalContentAlignment = VerticalAlignment.Center,
            Focusable = true,
        };
        if (!SystemParameters.HighContrast) button.Template = ButtonTemplate.Value;
        AutomationProperties.SetName(button, name);
        button.Click += click;
        return button;
    }

    public static Button GlyphButton(string glyph, string name, RoutedEventHandler click, double size = 16, double width = 36, double height = 32) =>
        SubtleButton(Theme.Glyph(glyph, size, Theme.TextPrimary), name, click, width, height);

    /// <summary>아이콘과 글자가 같이 있는 바탕 없는 작은 버튼("폴더 열기" 등).</summary>
    public static Button TextGlyphButton(string glyph, string text, RoutedEventHandler click)
    {
        var content = new StackPanel { Orientation = Orientation.Horizontal };
        var icon = Theme.Glyph(glyph, 13, Theme.TextSecondary);
        icon.Margin = new Thickness(0, 0, 6, 0);
        content.Children.Add(icon);
        content.Children.Add(Line(text, Theme.Caption, Theme.TextSecondary));
        var button = SubtleButton(content, text, click, height: 28);
        button.Padding = new Thickness(8, 0, 8, 0);
        return button;
    }

    /// <summary>탭 맨 위 줄: 제목(· 보조 글) | 오른쪽 버튼들(준 순서대로 왼쪽부터).</summary>
    public static DockPanel Header(string title, TextBlock? detail, params UIElement[] trailing)
    {
        var header = new DockPanel { LastChildFill = true, Margin = new Thickness(0, 0, 0, 8) };
        foreach (var element in trailing.Reverse())
        {
            DockPanel.SetDock(element, Dock.Right);
            header.Children.Add(element);
        }
        var heading = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        heading.Children.Add(Theme.Text(title, Theme.Body, strong: true));
        if (detail is not null)
        {
            detail.Margin = new Thickness(8, 1, 0, 0);
            heading.Children.Add(detail);
        }
        header.Children.Add(heading);
        return header;
    }

    /// <summary>빈 상태: 아이콘 · 제목 · 설명(· 버튼).</summary>
    public static StackPanel EmptyState(string glyph, string title, string? hint, FrameworkElement? action = null)
    {
        var panel = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 14, 0, 14) };
        var icon = Theme.Glyph(glyph, 24, Theme.TextSecondary);
        icon.HorizontalAlignment = HorizontalAlignment.Center;
        icon.Margin = new Thickness(0, 0, 0, 8);
        panel.Children.Add(icon);
        var heading = Theme.Text(title, Theme.Body, strong: true);
        heading.TextAlignment = TextAlignment.Center;
        panel.Children.Add(heading);
        if (!string.IsNullOrEmpty(hint))
        {
            var text = Theme.Text(hint, Theme.Caption, Theme.TextSecondary);
            text.TextAlignment = TextAlignment.Center;
            text.Margin = new Thickness(0, 4, 0, 0);
            text.MaxWidth = 420;
            panel.Children.Add(text);
        }
        if (action is not null)
        {
            action.HorizontalAlignment = HorizontalAlignment.Center;
            action.Margin = new Thickness(0, 8, 0, 0);
            panel.Children.Add(action);
        }
        return panel;
    }

    /// <summary>펼친 화면 위쪽의 탭(아이콘 하나짜리 라디오 버튼).</summary>
    public static RadioButton Tab(string glyph, string name)
    {
        var tab = new RadioButton
        {
            Content = Theme.Glyph(glyph, 16, Theme.TextPrimary),
            ToolTip = name,
            Width = 40,
            Height = 32,
            // Fluent 라디오 버튼은 최소 폭이 120이라 풀어 준다
            MinWidth = 0,
            MinHeight = 0,
            Padding = new Thickness(0),
            GroupName = "IslandTabs",
            HorizontalContentAlignment = HorizontalAlignment.Center,
            VerticalContentAlignment = VerticalAlignment.Center,
        };
        if (!SystemParameters.HighContrast) tab.Template = TabTemplate.Value;
        AutomationProperties.SetName(tab, name);
        return tab;
    }

    /// <summary>한 줄로 자르는 글자.</summary>
    public static TextBlock Line(string? text, double size = Theme.Body, string brush = Theme.TextPrimary, bool strong = false)
    {
        var block = Theme.Text(text, size, brush, strong);
        block.TextWrapping = TextWrapping.NoWrap;
        block.TextTrimming = TextTrimming.CharacterEllipsis;
        block.VerticalAlignment = VerticalAlignment.Center;
        return block;
    }

    /// <summary>미니 알림 한 줄: 아이콘 · 제목 · 보조 설명.</summary>
    public static FrameworkElement FlashRow(UIElement icon, string title, string? detail, string? automationName = null)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
        if (icon is FrameworkElement element) element.Margin = new Thickness(0, 0, 8, 0);
        row.Children.Add(icon);
        var titleBlock = Line(title, Theme.Caption + 1, Theme.TextPrimary, strong: true);
        titleBlock.MaxWidth = 220;
        row.Children.Add(titleBlock);
        if (!string.IsNullOrEmpty(detail))
        {
            var detailBlock = Line(detail, Theme.Caption, Theme.TextSecondary);
            detailBlock.Margin = new Thickness(8, 0, 0, 0);
            detailBlock.MaxWidth = 160;
            row.Children.Add(detailBlock);
        }
        AutomationProperties.SetName(row, automationName ?? (detail is null ? title : $"{title}, {detail}"));
        return row;
    }

    public static TextBlock FlashGlyph(string glyph, string brush = Theme.TextPrimary) => Theme.Glyph(glyph, 16, brush);

    /// <summary>모서리가 둥근 그림(앨범아트·미리보기).</summary>
    public static Border RoundedImage(ImageSource? source, double width, double height, double radius)
    {
        var image = new Image { Source = source, Stretch = Stretch.UniformToFill, Width = width, Height = height };
        RenderOptions.SetBitmapScalingMode(image, BitmapScalingMode.HighQuality);
        var border = new Border
        {
            Width = width,
            Height = height,
            CornerRadius = new CornerRadius(radius),
            Child = image,
            ClipToBounds = true,
        };
        border.SetResourceReference(Border.BackgroundProperty, Theme.Track);
        border.Loaded += (_, _) => ClipRounded(border, radius);
        border.SizeChanged += (_, _) => ClipRounded(border, radius);
        return border;
    }

    private static void ClipRounded(Border border, double radius) =>
        border.Clip = new RectangleGeometry(new Rect(0, 0, border.ActualWidth, border.ActualHeight), radius, radius);

    /// <summary>바이트(PNG·JPEG)를 작게 줄여 읽는다. 읽지 못하면 null.</summary>
    public static BitmapSource? Decode(byte[]? bytes, int pixelWidth)
    {
        if (bytes is not { Length: > 0 }) return null;
        try
        {
            var image = new BitmapImage();
            image.BeginInit();
            image.StreamSource = new MemoryStream(bytes);
            image.DecodePixelWidth = pixelWidth;
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.EndInit();
            image.Freeze();
            return image;
        }
        catch (Exception error) when (error is NotSupportedException or FileFormatException or InvalidOperationException or ArgumentException or IOException)
        {
            return null;
        }
    }

    /// <summary>파일에서 그림을 작게 줄여 읽는다(파일을 잠그지 않는다). 읽지 못하면 null.</summary>
    public static BitmapSource? DecodeFile(string path, int pixelWidth)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            var image = new BitmapImage();
            image.BeginInit();
            image.StreamSource = stream;
            image.DecodePixelWidth = pixelWidth;
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.CreateOptions = BitmapCreateOptions.IgnoreColorProfile;
            image.EndInit();
            image.Freeze();
            return image;
        }
        catch (Exception error) when (error is NotSupportedException or FileFormatException or InvalidOperationException or ArgumentException or IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    /// <summary>"방금" · "3분 전" · "2시간 전" · "어제" · "10월 3일".</summary>
    public static string Ago(DateTimeOffset date, DateTimeOffset now)
    {
        var span = now - date;
        if (span < TimeSpan.FromMinutes(1)) return "방금";
        if (span < TimeSpan.FromHours(1)) return $"{(int)span.TotalMinutes}분 전";
        if (span < TimeSpan.FromHours(24) && date.Date == now.Date) return $"{(int)span.TotalHours}시간 전";
        if (date.Date == now.Date.AddDays(-1)) return "어제";
        return date.ToString("M월 d일", CultureInfo.GetCultureInfo("ko-KR"));
    }
}

/// <summary>작은 원형 게이지(AI 사용량). 상태 색으로 채운다.</summary>
internal sealed class RingGauge : FrameworkElement
{
    public static readonly DependencyProperty FractionProperty = DependencyProperty.Register(
        nameof(Fraction), typeof(double), typeof(RingGauge), new FrameworkPropertyMetadata(0.0, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty FillProperty = DependencyProperty.Register(
        nameof(Fill), typeof(Brush), typeof(RingGauge), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty TrackProperty = DependencyProperty.Register(
        nameof(Track), typeof(Brush), typeof(RingGauge), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public RingGauge()
    {
        Width = 16;
        Height = 16;
        SetResourceReference(TrackProperty, Theme.Track);
        SetResourceReference(FillProperty, Theme.Success);
    }

    protected override AutomationPeer? OnCreateAutomationPeer() => null;

    public double Fraction { get => (double)GetValue(FractionProperty); set => SetValue(FractionProperty, value); }
    public Brush? Fill { get => (Brush?)GetValue(FillProperty); set => SetValue(FillProperty, value); }
    public Brush? Track { get => (Brush?)GetValue(TrackProperty); set => SetValue(TrackProperty, value); }

    public void Show(double fraction, string fillKey)
    {
        Fraction = fraction;
        SetResourceReference(FillProperty, fillKey);
    }

    protected override void OnRender(DrawingContext context)
    {
        var size = Math.Min(ActualWidth, ActualHeight);
        if (size <= 0) return;
        const double thickness = 2.5;
        var radius = (size - thickness) / 2;
        var center = new Point(ActualWidth / 2, ActualHeight / 2);
        context.DrawEllipse(null, new Pen(Track, thickness), center, radius, radius);
        var fraction = double.IsNaN(Fraction) ? 0 : Math.Clamp(Fraction, 0, 1);
        if (fraction <= 0) return;
        var pen = new Pen(Fill, thickness) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round };
        if (fraction >= 0.999)
        {
            context.DrawEllipse(null, pen, center, radius, radius);
            return;
        }
        var angle = fraction * 2 * Math.PI;
        var start = new Point(center.X, center.Y - radius);
        var end = new Point(center.X + radius * Math.Sin(angle), center.Y - radius * Math.Cos(angle));
        var geometry = new StreamGeometry();
        using (var path = geometry.Open())
        {
            path.BeginFigure(start, isFilled: false, isClosed: false);
            path.ArcTo(end, new Size(radius, radius), 0, fraction > 0.5, SweepDirection.Clockwise, isStroked: true, isSmoothJoin: false);
        }
        geometry.Freeze();
        context.DrawGeometry(null, pen, geometry);
    }
}

/// <summary>재생 중 표시(막대 4개). 계속 움직이면 투명 창을 매번 다시 그려야 해서 멈춘 모양으로 둔다.</summary>
internal sealed class EqualizerBars : FrameworkElement
{
    private static readonly double[] Heights = [0.55, 1.0, 0.7, 0.85];

    public static readonly DependencyProperty FillProperty = DependencyProperty.Register(
        nameof(Fill), typeof(Brush), typeof(EqualizerBars), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public EqualizerBars()
    {
        Width = 14;
        Height = 12;
        SetResourceReference(FillProperty, Theme.TextSecondary);
    }

    protected override AutomationPeer? OnCreateAutomationPeer() => null;

    public Brush? Fill { get => (Brush?)GetValue(FillProperty); set => SetValue(FillProperty, value); }

    protected override void OnRender(DrawingContext context)
    {
        var width = ActualWidth;
        var height = ActualHeight;
        if (width <= 0 || height <= 0) return;
        var bar = (width - 3 * 1.5) / 4;
        for (var index = 0; index < Heights.Length; index++)
        {
            var barHeight = Math.Max(height * Heights[index], 2);
            context.DrawRoundedRectangle(Fill, null, new Rect(index * (bar + 1.5), height - barHeight, bar, barHeight), bar / 2, bar / 2);
        }
    }
}

using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Mactatus.App.UI;

/// <summary>
/// Windows 11 Fluent 테마의 리소스 이름과 글자 모양. 색은 모두 테마 리소스로만 쓴다(라이트·다크·고대비에 맞게 바뀐다).
/// 리소스는 SetResourceReference로 연결한다(키가 없어도 앱이 죽지 않고 테마가 바뀌면 따라 바뀐다).
/// </summary>
internal static class Theme
{
    // 글자
    public const string TextPrimary = "TextFillColorPrimaryBrush";
    public const string TextSecondary = "TextFillColorSecondaryBrush";
    public const string TextTertiary = "TextFillColorTertiaryBrush";

    // 면·선
    public const string CardBackground = "CardBackgroundFillColorDefaultBrush";
    public const string CardStroke = "CardStrokeColorDefaultBrush";
    public const string Divider = "DividerStrokeColorDefaultBrush";
    public const string FlyoutStroke = "SurfaceStrokeColorFlyoutBrush";
    public const string WindowBase = "SolidBackgroundFillColorBaseBrush";
    public const string Track = "ControlAltFillColorQuarternaryBrush";

    /// <summary>고대비에서만 막대 바탕에 두르는 선(고대비의 바탕색은 창 바탕과 같아서 길이가 안 보인다).</summary>
    public const string TrackStroke = "ControlStrongStrokeColorDefaultBrush";
    public const string Accent = "AccentFillColorDefaultBrush";

    /// <summary>창 바탕이 비칠 때(아크릴) 쓰는 색. 스냅숏처럼 창 없이 그릴 때 바탕으로 쓴다.</summary>
    public const string AcrylicColor = "AcrylicBackgroundFillColorDefault";

    // 상태(정상 초록 / 70% 이상 노랑 / 90% 이상 빨강)
    public const string Success = "SystemFillColorSuccessBrush";
    public const string Caution = "SystemFillColorCautionBrush";
    public const string Critical = "SystemFillColorCriticalBrush";
    public const string Neutral = "SystemFillColorNeutralBrush";

    // Fluent 글자 크기(Caption 12, Body 14, Subtitle 20)
    public const double Caption = 12;
    public const double Body = 14;
    public const double Subtitle = 20;

    public static readonly FontFamily TextFont = new("Segoe UI Variable Text, Segoe UI, Malgun Gothic");
    public static readonly FontFamily DisplayFont = new("Segoe UI Variable Display, Segoe UI, Malgun Gothic");
    public static readonly FontFamily SymbolFont = new("Segoe Fluent Icons, Segoe MDL2 Assets");

    // Segoe Fluent Icons 글리프
    public const string GlyphRefresh = "\uE72C";
    public const string GlyphSettings = "\uE713";
    public const string GlyphInfo = "\uE946";
    public const string GlyphWarning = "\uE7BA";
    public const string GlyphError = "\uE783";
    public const string GlyphWifi = "\uE701";
    public const string GlyphUp = "\uE74A";
    public const string GlyphDown = "\uE74B";
    public const string GlyphApp = "\uECAA";
    public const string GlyphDiagnostic = "\uE9D9";
    public const string GlyphDevice = "\uE7F8";

    /// <summary>사용률에 맞는 상태 색 리소스 이름.</summary>
    public static string Status(double fraction) => fraction >= 0.9 ? Critical : fraction >= 0.7 ? Caution : Success;

    public static TextBlock Text(string? text, double size = Body, string brush = TextPrimary, bool strong = false)
    {
        var block = new TextBlock
        {
            Text = text ?? "",
            FontFamily = TextFont,
            FontSize = size,
            FontWeight = strong ? FontWeights.SemiBold : FontWeights.Normal,
            TextWrapping = TextWrapping.Wrap,
        };
        block.SetResourceReference(TextBlock.ForegroundProperty, brush);
        return block;
    }

    /// <summary>숫자가 바뀌어도 폭이 흔들리지 않게 고정폭 숫자를 쓰는 글자.</summary>
    public static TextBlock Number(string? text, double size = Body, string brush = TextPrimary, bool strong = false)
    {
        var block = Text(text, size, brush, strong);
        block.TextWrapping = TextWrapping.NoWrap;
        Typography.SetNumeralAlignment(block, FontNumeralAlignment.Tabular);
        return block;
    }

    public static TextBlock Glyph(string glyph, double size, string brush)
    {
        var block = new GlyphText
        {
            Text = glyph,
            FontFamily = SymbolFont,
            FontSize = size,
            VerticalAlignment = VerticalAlignment.Center,
        };
        block.SetResourceReference(TextBlock.ForegroundProperty, brush);
        return block;
    }

    /// <summary>설정 앱처럼 반투명 카드.</summary>
    public static Border Card(UIElement child, double padding = 12)
    {
        var card = new Border
        {
            Child = child,
            Padding = new Thickness(padding),
            CornerRadius = new CornerRadius(6),
            BorderThickness = new Thickness(1),
        };
        card.SetResourceReference(Border.BackgroundProperty, CardBackground);
        card.SetResourceReference(Border.BorderBrushProperty, CardStroke);
        return card;
    }

    public static Border DividerLine(double vertical = 4)
    {
        var line = new Border { Height = 1, Margin = new Thickness(0, vertical, 0, vertical), SnapsToDevicePixels = true };
        line.SetResourceReference(Border.BackgroundProperty, Divider);
        return line;
    }

    /// <summary>글리프 하나짜리 버튼(새로 고침·설정). 이름은 화면 읽기 프로그램과 도구 설명에 같이 쓴다.</summary>
    public static Button IconButton(string glyph, string name, RoutedEventHandler click)
    {
        var button = new Button
        {
            Content = Glyph(glyph, 16, TextPrimary),
            ToolTip = name,
            Width = 36,
            Height = 32,
            Padding = new Thickness(0),
        };
        AutomationProperties.SetName(button, name);
        button.Click += click;
        return button;
    }

    public static Button TextButton(string text, RoutedEventHandler click)
    {
        var button = new Button { Content = text, Padding = new Thickness(12, 5, 12, 6), MinWidth = 72 };
        button.Click += click;
        return button;
    }

    /// <summary>지금 테마가 어두운지(글자색이 밝으면 어두운 테마).</summary>
    public static bool IsDark()
    {
        if (Application.Current?.TryFindResource(TextPrimary) is SolidColorBrush brush)
        {
            var color = brush.Color;
            return 0.299 * color.R + 0.587 * color.G + 0.114 * color.B > 128;
        }
        return false;
    }

    /// <summary>색 리소스(브러시가 아닌 Color). 없으면 null.</summary>
    public static Color? ColorResource(string key) =>
        Application.Current?.TryFindResource(key) is Color color ? color : null;

    /// <summary>
    /// 막대 바탕의 테두리. 고대비에서만 그린다(고대비 테마의 막대 바탕색이 창 바탕과 같다).
    /// 고대비를 켜고 끄면 테마 리소스가 바뀌면서 막대를 다시 그리므로 그때마다 새로 정해진다.
    /// </summary>
    public static Pen? TrackOutline(Brush? stroke) =>
        SystemParameters.HighContrast && stroke is not null ? new Pen(stroke, 1) : null;
}

/// <summary>아이콘 글꼴 글자. 화면 읽기 프로그램이 뜻 없는 글자를 읽지 않게 자동화 트리에서 뺀다.</summary>
internal sealed class GlyphText : TextBlock
{
    protected override AutomationPeer? OnCreateAutomationPeer() => null;
}

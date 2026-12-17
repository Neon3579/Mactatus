using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Mactatus.App.Interop;
using Mactatus.Core.Settings;
using Microsoft.Win32;

namespace Mactatus.App.Tray;

/// <summary>
/// 알림 영역 아이콘을 그린다. Windows 11 알림 영역 아이콘처럼 단색 글리프로 그리고,
/// 70% 이상이면 노랑, 90% 이상이면 빨강(Fluent 테마의 SystemFillColorCaution·Critical과 같은 값)을 쓴다.
/// </summary>
internal static class TrayIconRenderer
{
    /// <summary>작업 표시줄 밝기에 맞춘 색.</summary>
    public readonly record struct Look(Color Glyph, Color Caution, Color Critical, bool HighContrast)
    {
        public Color Track => Color.FromArgb((byte)(Glyph.A * 0.35), Glyph.R, Glyph.G, Glyph.B);

        public Color Status(double fraction) =>
            HighContrast ? Glyph : fraction >= 0.9 ? Critical : fraction >= 0.7 ? Caution : Glyph;
    }

    private static readonly Typeface NumberFace = new(
        new FontFamily("Segoe UI Variable Display, Segoe UI"), FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal);

    /// <summary>작업 표시줄(시스템) 테마. 앱 테마와 따로 정할 수 있어서 레지스트리의 SystemUsesLightTheme를 본다.</summary>
    public static Look CurrentLook()
    {
        if (SystemParameters.HighContrast)
            return new Look(SystemColors.WindowTextColor, SystemColors.WindowTextColor, SystemColors.WindowTextColor, HighContrast: true);
        var light = false;
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            light = key?.GetValue("SystemUsesLightTheme") is int value && value != 0;
        }
        catch (Exception error) when (error is System.Security.SecurityException or UnauthorizedAccessException or IOException)
        {
            // 못 읽으면 어두운 작업 표시줄로 본다
        }
        return light ? LightLook : DarkLook;
    }

    /// <summary>밝은 작업 표시줄(Fluent 라이트 테마의 글자·주의·위험 색).</summary>
    public static Look LightLook => new(Color.FromArgb(0xE4, 0, 0, 0), Color.FromRgb(0x9D, 0x5D, 0x00), Color.FromRgb(0xC4, 0x2B, 0x1C), false);

    /// <summary>어두운 작업 표시줄(Fluent 다크 테마의 글자·주의·위험 색).</summary>
    public static Look DarkLook => new(Colors.White, Color.FromRgb(0xFC, 0xE1, 0x00), Color.FromRgb(0xFF, 0x99, 0xA4), false);

    /// <summary>작업 표시줄 배율에 맞는 작은 아이콘 크기(100%에서 16픽셀).</summary>
    public static int IconSize()
    {
        var taskbar = Native.FindWindow("Shell_TrayWnd", null);
        var dpi = taskbar != 0 ? Native.GetDpiForWindow(taskbar) : 0;
        if (dpi == 0) dpi = 96;
        var size = Native.GetSystemMetricsForDpi(Native.SM_CXSMICON, dpi);
        return size > 0 ? size : (int)Math.Round(16 * dpi / 96.0);
    }

    // 사용량 아이콘

    public static BitmapSource UsageIcon(UsageIconStyle style, double? percent, Look look, int size) => Render(size, context =>
    {
        var fraction = percent is { } value ? Math.Clamp(value / 100, 0, 1) : (double?)null;
        if (style == UsageIconStyle.Number && fraction is { } number)
            DrawNumber(context, size, (int)Math.Round(number * 100, MidpointRounding.AwayFromZero), look.Status(number));
        else
            DrawGauge(context, size, fraction, look);
    });

    /// <summary>원형 게이지: 흐린 원 위에 12시 방향부터 시계 방향으로 채운다.</summary>
    private static void DrawGauge(DrawingContext context, int size, double? fraction, Look look)
    {
        var thickness = Math.Max(2.0, Math.Round(size / 8.0));
        var radius = size / 2.0 - thickness / 2 - Math.Max(0.5, size / 32.0);
        var center = new Point(size / 2.0, size / 2.0);
        context.DrawEllipse(null, Pen(look.Track, thickness), center, radius, radius);
        if (fraction is not { } value || value <= 0) return;
        var pen = Pen(look.Status(value), thickness);
        if (value >= 0.999)
        {
            context.DrawEllipse(null, pen, center, radius, radius);
            return;
        }
        var angle = value * 2 * Math.PI;
        var start = new Point(center.X, center.Y - radius);
        var end = new Point(center.X + radius * Math.Sin(angle), center.Y - radius * Math.Cos(angle));
        var geometry = new StreamGeometry();
        using (var path = geometry.Open())
        {
            path.BeginFigure(start, isFilled: false, isClosed: false);
            path.ArcTo(end, new Size(radius, radius), 0, isLargeArc: value > 0.5, SweepDirection.Clockwise, isStroked: true, isSmoothJoin: false);
        }
        geometry.Freeze();
        context.DrawGeometry(null, pen, geometry);
    }

    // 시스템 아이콘

    public static BitmapSource SystemIcon(SystemIconStyle style, double? cpu, IReadOnlyList<double> history, Look look, int size) => Render(size, context =>
    {
        switch (style)
        {
            case SystemIconStyle.Number when cpu is { } value:
                DrawNumber(context, size, (int)Math.Round(value * 100, MidpointRounding.AwayFromZero), look.Status(value));
                break;
            case SystemIconStyle.Graph:
                DrawGraph(context, size, history, look);
                break;
            default:
                DrawChip(context, size, look);
                break;
        }
    });

    /// <summary>테두리 안의 CPU 그래프(최근 30개).</summary>
    private static void DrawGraph(DrawingContext context, int size, IReadOnlyList<double> history, Look look)
    {
        var line = Math.Max(1.0, size / 16.0);
        var frame = new Rect(line / 2, size * 0.125 + line / 2, size - line, size * 0.75 - line);
        context.DrawRoundedRectangle(null, Pen(look.Track, line), frame, size / 8.0, size / 8.0);
        var values = history.Skip(Math.Max(0, history.Count - 30)).ToList();
        if (values.Count < 2) return;
        var inner = Rect.Inflate(frame, -line * 1.5, -line * 1.5);
        var step = inner.Width / (values.Count - 1);
        var points = values.Select((value, index) =>
            new Point(inner.Left + index * step, inner.Bottom - inner.Height * Math.Clamp(value, 0, 1))).ToList();

        var area = new StreamGeometry();
        using (var path = area.Open())
        {
            path.BeginFigure(new Point(points[0].X, inner.Bottom), isFilled: true, isClosed: true);
            path.PolyLineTo(points, isStroked: false, isSmoothJoin: false);
            path.LineTo(new Point(points[^1].X, inner.Bottom), isStroked: false, isSmoothJoin: false);
        }
        area.Freeze();
        var color = look.Status(values[^1]);
        context.DrawGeometry(new SolidColorBrush(Color.FromArgb((byte)(color.A * 0.4), color.R, color.G, color.B)), null, area);

        var stroke = new StreamGeometry();
        using (var path = stroke.Open())
        {
            path.BeginFigure(points[0], isFilled: false, isClosed: false);
            path.PolyLineTo(points.Skip(1).ToList(), isStroked: true, isSmoothJoin: true);
        }
        stroke.Freeze();
        context.DrawGeometry(null, Pen(color, Math.Max(1.0, size / 14.0)), stroke);
    }

    /// <summary>칩 모양(몸체 + 양옆 핀 3개씩).</summary>
    private static void DrawChip(DrawingContext context, int size, Look look)
    {
        var line = Math.Max(1.0, Math.Round(size / 12.0));
        var pen = Pen(look.Glyph, line);
        var inset = size * 0.24;
        var body = new Rect(inset, inset, size - inset * 2, size - inset * 2);
        context.DrawRoundedRectangle(null, pen, body, size / 16.0, size / 16.0);
        var core = Rect.Inflate(body, -body.Width * 0.3, -body.Height * 0.3);
        context.DrawRectangle(new SolidColorBrush(look.Glyph), null, core);
        var pin = size * 0.14;
        for (var i = 1; i <= 3; i++)
        {
            var offset = body.Left + body.Width * i / 4;
            context.DrawLine(pen, new Point(offset, body.Top), new Point(offset, body.Top - pin));
            context.DrawLine(pen, new Point(offset, body.Bottom), new Point(offset, body.Bottom + pin));
            var vertical = body.Top + body.Height * i / 4;
            context.DrawLine(pen, new Point(body.Left, vertical), new Point(body.Left - pin, vertical));
            context.DrawLine(pen, new Point(body.Right, vertical), new Point(body.Right + pin, vertical));
        }
    }

    /// <summary>아이콘 칸에 맞춘 숫자(100은 글자를 줄여 넣는다).</summary>
    private static void DrawNumber(DrawingContext context, int size, int value, Color color)
    {
        var text = value.ToString(CultureInfo.InvariantCulture);
        var fontSize = size * 0.78;
        FormattedText formatted;
        do
        {
            formatted = new FormattedText(text, CultureInfo.InvariantCulture, FlowDirection.LeftToRight, NumberFace, fontSize,
                new SolidColorBrush(color), 1.0);
            fontSize -= 0.5;
        }
        while (formatted.WidthIncludingTrailingWhitespace > size && fontSize > 4);
        var origin = new Point((size - formatted.WidthIncludingTrailingWhitespace) / 2, (size - formatted.Height) / 2);
        context.DrawText(formatted, origin);
    }

    // 공통

    private static Pen Pen(Color color, double thickness)
    {
        var pen = new Pen(new SolidColorBrush(color), thickness) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round, LineJoin = PenLineJoin.Round };
        pen.Freeze();
        return pen;
    }

    public static BitmapSource Render(int size, Action<DrawingContext> draw)
    {
        var visual = new DrawingVisual();
        RenderOptions.SetEdgeMode(visual, EdgeMode.Unspecified);
        TextOptions.SetTextRenderingMode(visual, TextRenderingMode.Grayscale);
        using (var context = visual.RenderOpen()) draw(context);
        var bitmap = new RenderTargetBitmap(size, size, 96, 96, PixelFormats.Pbgra32);
        bitmap.Render(visual);
        bitmap.Freeze();
        return bitmap;
    }

    /// <summary>32비트 아이콘(HICON)으로 바꾼다. 쓴 뒤 DestroyIcon으로 지워야 한다.</summary>
    public static unsafe nint ToIcon(BitmapSource bitmap)
    {
        var width = bitmap.PixelWidth;
        var height = bitmap.PixelHeight;
        var stride = width * 4;
        var pixels = new byte[stride * height];
        bitmap.CopyPixels(pixels, stride, 0);
        // WPF는 미리 곱한 알파(premultiplied)를 쓰고, 아이콘은 곱하지 않은 알파를 쓴다
        for (var i = 0; i < pixels.Length; i += 4)
        {
            var alpha = pixels[i + 3];
            if (alpha is 0 or 255) continue;
            pixels[i] = (byte)Math.Min(255, pixels[i] * 255 / alpha);
            pixels[i + 1] = (byte)Math.Min(255, pixels[i + 1] * 255 / alpha);
            pixels[i + 2] = (byte)Math.Min(255, pixels[i + 2] * 255 / alpha);
        }

        var header = new Native.BITMAPINFOHEADER
        {
            biSize = sizeof(Native.BITMAPINFOHEADER),
            biWidth = width,
            biHeight = height, // 아래에서 위로 쌓는 DIB
            biPlanes = 1,
            biBitCount = 32,
        };
        var color = Native.CreateDIBSection(0, ref header, 0, out var bits, 0, 0);
        if (color == 0 || bits == null) return 0;
        for (var row = 0; row < height; row++)
            Marshal.Copy(pixels, row * stride, (nint)bits + (height - 1 - row) * stride, stride);

        // 마스크는 모두 0(알파 채널을 그대로 쓴다). 1비트 비트맵의 줄은 16비트 단위로 맞춘다
        var mask = new byte[(width + 15) / 16 * 2 * height];
        nint maskBitmap;
        fixed (byte* maskBits = mask) maskBitmap = Native.CreateBitmap(width, height, 1, 1, maskBits);

        var info = new Native.ICONINFO { fIcon = 1, hbmMask = maskBitmap, hbmColor = color };
        var icon = Native.CreateIconIndirect(ref info);
        Native.DeleteObject(color);
        if (maskBitmap != 0) Native.DeleteObject(maskBitmap);
        return icon;
    }
}

namespace Mactatus.Core.Layout;

/// <summary>화면 좌표(물리 픽셀) 사각형. 보조 모니터는 음수 좌표일 수 있다.</summary>
public readonly record struct PixelRect(int Left, int Top, int Right, int Bottom)
{
    public int Width => Right - Left;
    public int Height => Bottom - Top;
    public int CenterX => (Left + Right) / 2;
    public int CenterY => (Top + Bottom) / 2;
}

public enum TaskbarEdge
{
    Bottom,
    Top,
    Left,
    Right,
}

/// <summary>
/// 알림 영역 창을 어디에 띄울지(Windows 11 창처럼 작업 표시줄에서 12px 띄우고, 아이콘 가운데에 맞추고, 화면 밖으로 나가지 않게).
/// 모든 값은 물리 픽셀이고 <c>scale</c>은 그 모니터의 배율(100% = 1)이다.
/// </summary>
public static class FlyoutPlacement
{
    /// <summary>작업 표시줄·화면 가장자리와의 간격(DIP).</summary>
    public const double Margin = 12;

    /// <summary>자동 숨김 작업 표시줄이 다시 나타날 때의 높이(DIP).</summary>
    public const double AutoHideTaskbar = 48;

    /// <summary>창이 이보다 작아지지는 않게 한다(DIP).</summary>
    public const double MinimumHeight = 200;

    /// <summary>작업 표시줄이 자동으로 숨으면 작업 영역이 화면 전체와 같다.</summary>
    public static bool IsAutoHide(PixelRect monitor, PixelRect work) => monitor == work;

    /// <summary>작업 표시줄이 있는 쪽. 자동 숨김이면 아이콘(또는 마우스)에서 가장 가까운 화면 가장자리.</summary>
    public static TaskbarEdge Edge(PixelRect anchor, PixelRect monitor, PixelRect work)
    {
        if (work.Bottom < monitor.Bottom) return TaskbarEdge.Bottom;
        if (work.Top > monitor.Top) return TaskbarEdge.Top;
        if (work.Left > monitor.Left) return TaskbarEdge.Left;
        if (work.Right < monitor.Right) return TaskbarEdge.Right;
        var distances = new[]
        {
            (Edge: TaskbarEdge.Bottom, Distance: monitor.Bottom - anchor.Bottom),
            (Edge: TaskbarEdge.Top, Distance: anchor.Top - monitor.Top),
            (Edge: TaskbarEdge.Left, Distance: anchor.Left - monitor.Left),
            (Edge: TaskbarEdge.Right, Distance: monitor.Right - anchor.Right),
        };
        // 같으면 앞의 것(아래)
        return distances.MinBy(item => item.Distance).Edge;
    }

    /// <summary>창이 가질 수 있는 가장 큰 높이(DIP). 넘치면 창 안에서 스크롤한다.</summary>
    public static double MaxHeight(PixelRect anchor, PixelRect monitor, PixelRect work, double scale)
    {
        scale = Scale(scale);
        var available = work.Height - 2 * Margin * scale;
        if (IsAutoHide(monitor, work) && Edge(anchor, monitor, work) is TaskbarEdge.Bottom or TaskbarEdge.Top)
            available -= AutoHideTaskbar * scale;
        return Math.Max(MinimumHeight, available / scale);
    }

    /// <summary>창의 왼쪽 위 좌표.</summary>
    public static (int X, int Y) Place(PixelRect anchor, PixelRect monitor, PixelRect work, int width, int height, double scale)
    {
        scale = Scale(scale);
        var margin = (int)Math.Round(Margin * scale);
        var inset = IsAutoHide(monitor, work) ? (int)Math.Round(AutoHideTaskbar * scale) : 0;
        int x, y;
        switch (Edge(anchor, monitor, work))
        {
            case TaskbarEdge.Top:
                x = anchor.CenterX - width / 2;
                y = work.Top + margin + inset;
                break;
            case TaskbarEdge.Left:
                x = work.Left + margin + inset;
                y = anchor.CenterY - height / 2;
                break;
            case TaskbarEdge.Right:
                x = work.Right - width - margin - inset;
                y = anchor.CenterY - height / 2;
                break;
            default:
                x = anchor.CenterX - width / 2;
                y = work.Bottom - height - margin - inset;
                break;
        }
        return (Clamp(x, work.Left + margin, work.Right - width - margin), Clamp(y, work.Top + margin, work.Bottom - height - margin));
    }

    private static double Scale(double scale) => double.IsNaN(scale) || scale <= 0 ? 1 : scale;

    /// <summary>창이 작업 영역보다 크면 왼쪽(위)에 맞춘다.</summary>
    private static int Clamp(int value, int minimum, int maximum) => maximum < minimum ? minimum : Math.Clamp(value, minimum, maximum);
}

using Mactatus.Core.Layout;

namespace Mactatus.Core.Island;

/// <summary>
/// 다이나믹 아일랜드의 크기와 자리. 크기는 DIP(배율 100% 기준), 화면 좌표는 물리 픽셀이다.
/// 창은 가장 크게 펼친 모양이 들어가는 크기로 고정하고(맥 노치와 같은 방식) 그 안에서 검은 모양만 바꾼다.
/// 모양 밖은 완전히 투명해서 클릭이 아래 창으로 그대로 간다.
/// </summary>
public static class IslandLayout
{
    /// <summary>미니 상태 높이.</summary>
    public const double CompactHeight = 36;

    /// <summary>화면(작업 영역) 위쪽과 아일랜드 사이 간격.</summary>
    public const double TopGap = 8;

    public const double CompactMinWidth = 140;
    public const double CompactMaxWidth = 420;

    public const double ExpandedWidth = 600;
    public const double ExpandedMinHeight = 200;
    public const double ExpandedMaxHeight = 480;

    /// <summary>펼친 모양의 모서리 반지름(미니는 높이의 절반 = 알약 모양).</summary>
    public const double ExpandedRadius = 28;

    /// <summary>모양 둘레의 그림자 여유(왼쪽·오른쪽·아래).</summary>
    public const double ShadowMargin = 32;

    /// <summary>창 크기(DIP).</summary>
    public static double WindowWidth => ExpandedWidth + ShadowMargin * 2;

    public static double WindowHeight => TopGap + ExpandedMaxHeight + ShadowMargin;

    /// <summary>
    /// 창 영역(픽셀): 모니터 가운데, 작업 영역 맨 위(작업 표시줄이 위에 있으면 그 아래).
    /// </summary>
    public static PixelRect WindowBounds(PixelRect monitor, PixelRect work, double scale)
    {
        scale = double.IsNaN(scale) || scale <= 0 ? 1 : scale;
        var width = (int)Math.Ceiling(WindowWidth * scale);
        var height = (int)Math.Ceiling(WindowHeight * scale);
        var left = monitor.CenterX - width / 2;
        return new PixelRect(left, work.Top, left + width, work.Top + height);
    }

    /// <summary>모양 높이에 맞는 모서리 반지름: 낮으면 알약, 높으면 둥근 사각형.</summary>
    public static double Radius(double height) => Math.Max(0, Math.Min(height / 2, ExpandedRadius));

    public static double CompactWidth(double requested) =>
        double.IsNaN(requested) ? CompactMinWidth : Math.Clamp(requested, CompactMinWidth, CompactMaxWidth);

    public static double ExpandedHeight(double content) =>
        double.IsNaN(content) ? ExpandedMinHeight : Math.Clamp(content, ExpandedMinHeight, ExpandedMaxHeight);
}

/// <summary>
/// 여러 모듈이 동시에 미니로 보여줄 것이 있을 때의 우선순위(맥 계획서 4.4와 같음):
/// 일시 알림 &gt; 다운로드 진행 &gt; 음악 재생 &gt; 기본 상태(AI 사용량 · CPU).
/// </summary>
public static class IslandPriority
{
    public const int Alert = 300;
    public const int Download = 200;
    public const int Media = 100;
    public const int Overview = 0;

    /// <summary>우선순위가 가장 높은 것(같으면 앞의 것). 보여줄 것이 없으면(null) 건너뛴다.</summary>
    public static T? Pick<T>(IEnumerable<T> items, Func<T, int?> priority) where T : class
    {
        T? best = null;
        var bestPriority = int.MinValue;
        foreach (var item in items)
        {
            if (priority(item) is not { } value || value <= bestPriority) continue;
            best = item;
            bestPriority = value;
        }
        return best;
    }
}

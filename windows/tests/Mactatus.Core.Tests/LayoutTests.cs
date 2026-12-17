using Mactatus.Core.Layout;

namespace Mactatus.Core.Tests;

/// <summary>알림 영역 창 위치(물리 픽셀). 창 크기 362×400은 내용 360 + 테두리 2.</summary>
internal static class LayoutTests
{
    private static readonly PixelRect Screen = new(0, 0, 1920, 1080);

    [Test]
    public static void AboveBottomTaskbarCenteredOnIcon()
    {
        var work = new PixelRect(0, 0, 1920, 1032);
        var icon = new PixelRect(1700, 1040, 1724, 1072);
        Check.Equal(TaskbarEdge.Bottom, FlyoutPlacement.Edge(icon, Screen, work));
        Check.Equal((1531, 620), FlyoutPlacement.Place(icon, Screen, work, 362, 400, 1), "아이콘 가운데, 작업 표시줄에서 12px 위");
        Check.Near(1008, FlyoutPlacement.MaxHeight(icon, Screen, work, 1), what: "작업 영역 − 위아래 여백");
    }

    [Test]
    public static void StaysInsideWorkArea()
    {
        var work = new PixelRect(0, 0, 1920, 1032);
        var corner = new PixelRect(1880, 1040, 1904, 1072);
        Check.Equal((1546, 620), FlyoutPlacement.Place(corner, Screen, work, 362, 400, 1), "오른쪽 끝 아이콘이면 화면 안으로");
        Check.Equal(12, FlyoutPlacement.Place(corner, Screen, work, 362, 2000, 1).Y, "작업 영역보다 크면 위에 맞춤");
        Check.Near(200, FlyoutPlacement.MaxHeight(corner, Screen, new PixelRect(0, 0, 1920, 100), 1), what: "최소 높이");
    }

    [Test]
    public static void OtherTaskbarEdges()
    {
        var top = new PixelRect(0, 48, 1920, 1080);
        Check.Equal(TaskbarEdge.Top, FlyoutPlacement.Edge(new PixelRect(1700, 8, 1724, 40), Screen, top));
        Check.Equal((1531, 60), FlyoutPlacement.Place(new PixelRect(1700, 8, 1724, 40), Screen, top, 362, 400, 1));

        var left = new PixelRect(48, 0, 1920, 1080);
        Check.Equal((60, 316), FlyoutPlacement.Place(new PixelRect(8, 500, 40, 532), Screen, left, 362, 400, 1));

        var right = new PixelRect(0, 0, 1872, 1080);
        Check.Equal(TaskbarEdge.Right, FlyoutPlacement.Edge(new PixelRect(1880, 500, 1912, 532), Screen, right));
        Check.Equal((1498, 316), FlyoutPlacement.Place(new PixelRect(1880, 500, 1912, 532), Screen, right, 362, 400, 1));
    }

    [Test]
    public static void AutoHideTaskbarLeavesRoom()
    {
        Check.True(FlyoutPlacement.IsAutoHide(Screen, Screen));
        var bottomIcon = new PixelRect(1700, 1050, 1724, 1078);
        Check.Equal(TaskbarEdge.Bottom, FlyoutPlacement.Edge(bottomIcon, Screen, Screen));
        Check.Equal((1531, 620), FlyoutPlacement.Place(bottomIcon, Screen, Screen, 362, 400, 1), "다시 나타날 작업 표시줄(48px)만큼 더 띄움");
        Check.Near(1008, FlyoutPlacement.MaxHeight(bottomIcon, Screen, Screen, 1));

        var topIcon = new PixelRect(1700, 2, 1724, 30);
        Check.Equal(TaskbarEdge.Top, FlyoutPlacement.Edge(topIcon, Screen, Screen));
        Check.Equal(60, FlyoutPlacement.Place(topIcon, Screen, Screen, 362, 400, 1).Y);
    }

    [Test]
    public static void ScaledMonitorLeftOfPrimary()
    {
        // 150% 배율 보조 모니터(주 모니터 왼쪽이라 좌표가 음수)
        var monitor = new PixelRect(-2880, 0, 0, 1620);
        var work = new PixelRect(-2880, 0, 0, 1548);
        var icon = new PixelRect(-300, 1560, -264, 1608);
        Check.Equal((-561, 930), FlyoutPlacement.Place(icon, monitor, work, 543, 600, 1.5), "여백 18px, 오른쪽 끝에 맞춤");
        Check.Near(1008, FlyoutPlacement.MaxHeight(icon, monitor, work, 1.5), what: "DIP 단위");
        Check.Equal((1531, 620), FlyoutPlacement.Place(new PixelRect(1700, 1040, 1724, 1072), Screen, new PixelRect(0, 0, 1920, 1032), 362, 400, double.NaN), "배율을 못 읽으면 100%");
    }
}

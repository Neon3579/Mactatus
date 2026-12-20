using Mactatus.Core.Island;
using Mactatus.Core.Layout;
using Mactatus.Core.Platform;

namespace Mactatus.Core.Tests;

internal static class IslandTests
{
    [Test]
    public static void WindowSitsAtTopCenterOfMonitor()
    {
        // 4K 200%, 작업 표시줄 아래
        var monitor = new PixelRect(0, 0, 3840, 2160);
        var work = new PixelRect(0, 0, 3840, 2064);
        var bounds = IslandLayout.WindowBounds(monitor, work, 2);
        Check.Equal(1920, bounds.CenterX, "가운데");
        Check.Equal(0, bounds.Top, "위");
        Check.Equal((int)Math.Ceiling(IslandLayout.WindowWidth * 2), bounds.Width, "폭");

        // 작업 표시줄이 위에 있으면 그 아래부터
        var topBar = IslandLayout.WindowBounds(new PixelRect(3840, 0, 6400, 1440), new PixelRect(3840, 48, 6400, 1440), 1);
        Check.Equal(48, topBar.Top, "위쪽 작업 표시줄 아래");
        Check.Equal(5120, topBar.CenterX, "보조 모니터 가운데");

        // 왼쪽 작업 표시줄이 있어도 모니터 가운데
        var left = IslandLayout.WindowBounds(new PixelRect(0, 0, 1920, 1080), new PixelRect(48, 0, 1920, 1080), 1);
        Check.Equal(960, left.CenterX, "모니터 가운데");
    }

    [Test]
    public static void ShapeSizesStayInRange()
    {
        Check.Near(IslandLayout.CompactHeight / 2, IslandLayout.Radius(IslandLayout.CompactHeight), what: "미니는 알약");
        Check.Near(IslandLayout.ExpandedRadius, IslandLayout.Radius(300), what: "펼침은 둥근 사각형");
        Check.Near(IslandLayout.CompactMinWidth, IslandLayout.CompactWidth(10), what: "최소 폭");
        Check.Near(IslandLayout.CompactMaxWidth, IslandLayout.CompactWidth(5000), what: "최대 폭");
        Check.Near(IslandLayout.ExpandedMinHeight, IslandLayout.ExpandedHeight(double.NaN), what: "모르면 최소 높이");
        Check.Near(IslandLayout.ExpandedMaxHeight, IslandLayout.ExpandedHeight(9000), what: "최대 높이");
    }

    [Test]
    public static void PriorityPicksHighestThenFirst()
    {
        var items = new[] { ("overview", (int?)0), ("media", 100), ("none", null), ("download", 200), ("alert-a", 300), ("alert-b", 300) }
            .Select(item => new Box(item.Item1, item.Item2)).ToList();
        Check.Equal("alert-a", IslandPriority.Pick(items, box => box.Priority)?.Name, "알림 먼저, 같으면 앞의 것");
        Check.Equal("download", IslandPriority.Pick(items.Where(box => box.Priority < 300), box => box.Priority)?.Name, "다운로드");
        Check.Null(IslandPriority.Pick(items.Where(box => box.Priority is null), box => box.Priority), "보여줄 것 없음");
    }

    private sealed record Box(string Name, int? Priority);

    [Test]
    public static void NowPlayingEstimatesElapsed()
    {
        var at = Fixtures.Now;
        var playing = new NowPlaying
        {
            AppId = "Spotify.exe",
            Title = "곡",
            IsPlaying = true,
            Duration = TimeSpan.FromSeconds(200),
            Position = TimeSpan.FromSeconds(60),
            PositionAt = at,
        };
        Check.Equal(TimeSpan.FromSeconds(70), playing.Elapsed(at.AddSeconds(10)), "재생 중이면 흐른 만큼");
        Check.Equal(TimeSpan.FromSeconds(80), (playing with { PlaybackRate = 2 }).Elapsed(at.AddSeconds(10)), "2배속");
        Check.Equal(TimeSpan.FromSeconds(200), playing.Elapsed(at.AddHours(1)), "곡 길이를 넘지 않음");
        Check.Equal(TimeSpan.FromSeconds(60), (playing with { IsPlaying = false }).Elapsed(at.AddSeconds(10)), "멈췄으면 그대로");
        Check.Null(playing with { Position = null } is { } none ? none.Elapsed(at) : null, "위치 모름");
        Check.Equal("가수 — 앨범", (playing with { Artist = "가수", Album = "앨범" }).Subtitle, "부제");
        Check.Equal("가수", (playing with { Artist = "가수", Album = " " }).Subtitle, "빈 앨범 빼기");
    }

    [Test]
    public static void MediaFormatsTimeAndAppName()
    {
        Check.Equal("0:00", MediaFormat.Time(TimeSpan.Zero), "0");
        Check.Equal("3:05", MediaFormat.Time(TimeSpan.FromSeconds(185.9)), "내림");
        Check.Equal("1:02:03", MediaFormat.Time(TimeSpan.FromSeconds(3723)), "한 시간 넘음");
        Check.Equal("Spotify", MediaFormat.AppName("Spotify.exe"), "exe");
        Check.Equal("Spotify", MediaFormat.AppName("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "스토어 앱");
        Check.Equal("MSEdge", MediaFormat.AppName("MSEdge"), "그대로");
    }

    [Test]
    public static void DownloadNamesFollowBrowsers()
    {
        Check.True(DownloadNames.IsPartial(@"C:\Users\a\Downloads\setup.exe.crdownload"), "Chrome·Edge");
        Check.True(DownloadNames.IsPartial("movie.mp4.part"), "Firefox");
        Check.True(!DownloadNames.IsPartial("report.pdf"), "다 받은 파일");
        Check.Equal("setup.exe", DownloadNames.FinalName(@"C:\Users\a\Downloads\setup.exe.crdownload"), "원래 이름");
        Check.Equal("report.pdf", DownloadNames.FinalName("report.pdf"), "그대로");
        Check.Null(DownloadNames.FinalName("Unconfirmed 958315.crdownload"), "아직 이름 모름");
        Check.Null(DownloadNames.FinalName("확인되지 않음 958315.crdownload"), "한국어 Chrome");
    }

    [Test]
    public static void RateMeterUsesRecentWindow()
    {
        var meter = new RateMeter(TimeSpan.FromSeconds(3));
        meter.Add(TimeSpan.Zero, 0);
        Check.Null(meter.BytesPerSecond, "한 번만 재면 모름");
        meter.Add(TimeSpan.FromSeconds(1), 1000);
        Check.Near(1000, meter.BytesPerSecond ?? -1, what: "초당 1000");
        meter.Add(TimeSpan.FromSeconds(2), 2000);
        meter.Add(TimeSpan.FromSeconds(10), 2000);
        Check.Near(0, meter.BytesPerSecond ?? -1, what: "멈추면 0");
    }

    [Test]
    public static void TrayAddsToFrontAndExpires()
    {
        var now = Fixtures.Now;
        var old = new TrayItem(Guid.NewGuid(), @"C:\a.txt", false, now.AddHours(-30));
        var recent = new TrayItem(Guid.NewGuid(), @"C:\b.txt", false, now.AddHours(-1));
        var again = new TrayItem(Guid.NewGuid(), @"c:\A.TXT", false, now);
        var items = TrayRules.Adding([again], [old, recent]);
        Check.Sequence([@"c:\A.TXT", @"C:\b.txt"], items.Select(item => item.Path), "같은 파일은 맨 앞으로 하나만");
        Check.Sequence([old.Id], TrayRules.Expired([old, recent], 24, now).Select(item => item.Id), "24시간 지난 것");
        Check.Equal(0, TrayRules.Expired([old], 0, now).Count, "0이면 안 비움");
        Check.Equal("a.txt", old.Name, "이름");
        Check.Equal("folder", new TrayItem(Guid.NewGuid(), @"C:\x\folder\", false, now).Name, "폴더 이름");
    }

    [Test]
    public static void TrayDiskCopiesAndDiscards()
    {
        var root = Path.Combine(Path.GetTempPath(), "mactatus-tray-" + Guid.NewGuid().ToString("N"));
        try
        {
            Directory.CreateDirectory(root);
            var source = Path.Combine(root, "note.txt");
            File.WriteAllText(source, "hello");
            var disk = new TrayDisk(Path.Combine(root, "Tray"));
            var copy = Check.NotNull(disk.MakeItem(source, copy: true, Fixtures.Now), "복사본");
            Check.True(copy.IsCopy && File.Exists(copy.Path) && copy.Path != source, "보관 폴더에 복사");
            var reference = Check.NotNull(disk.MakeItem(source, copy: false, Fixtures.Now), "원본 참조");
            Check.Equal(source, reference.Path, "원본 경로");
            Check.Null(disk.MakeItem(Path.Combine(root, "없음.txt"), copy: false, Fixtures.Now), "없는 파일");

            disk.Save([copy, reference]);
            Check.Sequence([copy.Id, reference.Id], disk.Load().Select(item => item.Id), "저장·불러오기");

            disk.Discard(reference);
            Check.True(File.Exists(source), "원본은 지우지 않음");
            disk.Discard(copy);
            Check.True(!File.Exists(copy.Path), "복사본은 지움");
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }

    [Test]
    public static void ClipboardSkipsSecretsAndKeepsLimit()
    {
        Check.True(ClipboardRules.ShouldSkip([ClipboardRules.ExcludeFormat, "UnicodeText"], _ => null), "비밀번호 관리자 표시");
        Check.True(ClipboardRules.ShouldSkip([ClipboardRules.ViewerIgnoreFormat], _ => null), "Clipboard Viewer Ignore");
        Check.True(ClipboardRules.ShouldSkip([ClipboardRules.HistoryFormat], _ => 0), "기록 금지(0)");
        Check.True(!ClipboardRules.ShouldSkip([ClipboardRules.HistoryFormat], _ => 1), "기록 허용(1)");
        Check.True(!ClipboardRules.ShouldSkip(["UnicodeText"], _ => null), "보통 글");

        var now = Fixtures.Now;
        var pinned = ClipboardItem.FromText("고정", now) with { IsPinned = true };
        var items = new List<ClipboardItem> { pinned };
        for (var index = 0; index < 3; index++)
            items = ClipboardRules.Adding(ClipboardItem.FromText($"글 {index}", now), items, limit: 2).Items.ToList();
        Check.Sequence(["글 2", "글 1", "고정"], items.Select(item => item.Text), "고정 빼고 2개");

        var again = ClipboardRules.Adding(ClipboardItem.FromText("고정", now), items, limit: 2);
        Check.Equal("고정", again.Items[0].Text, "같은 글은 맨 앞으로");
        Check.True(again.Items[0].IsPinned, "고정 이어받기");
        Check.Equal(3, again.Items.Count, "하나만 남김");

        var image = ClipboardItem.FromImage("a.dat", "abc", now);
        var sameImage = ClipboardItem.FromImage("b.dat", "abc", now);
        var withImage = ClipboardRules.Adding(image, [], 5).Items;
        var replaced = ClipboardRules.Adding(sameImage, withImage, 5);
        Check.Equal("b.dat", replaced.Items[0].ImageName, "같은 그림은 새것만");
        Check.Sequence(["a.dat"], replaced.Removed.Select(item => item.ImageName), "예전 그림 파일 지움");

        // 개수 설정을 줄이면 고정한 것은 남기고 오래된 것부터 뺀다
        var trimmed = ClipboardRules.Trimmed(items, 1);
        Check.Sequence(["글 2", "고정"], trimmed.Items.Select(item => item.Text), "줄인 개수");
        Check.Sequence(["글 1"], trimmed.Removed.Select(item => item.Text), "뺀 항목");
    }

    [Test]
    public static void ClipboardSummaryAndSearch()
    {
        var now = Fixtures.Now;
        Check.Equal("둘째 줄", ClipboardItem.FromText("\n  \n 둘째 줄 \n셋째", now).Summary, "비어 있지 않은 첫 줄");
        Check.Equal("a.txt 외 1개", ClipboardItem.FromFiles([@"C:\a.txt", @"C:\b.txt"], now).Summary, "파일 여러 개");
        Check.Equal("이미지", ClipboardItem.FromImage("x.dat", "h", now).Summary, "그림");
        var items = new[] { ClipboardItem.FromText("Hello World", now), ClipboardItem.FromText("안녕", now) with { IsPinned = true } };
        Check.Sequence(["안녕", "Hello World"], ClipboardRules.Filtered(items, "").Select(item => item.Text), "고정 먼저");
        Check.Sequence(["Hello World"], ClipboardRules.Filtered(items, "world").Select(item => item.Text), "대소문자 무시 검색");
    }

    [Test]
    public static void ClipboardDiskProtectsContent()
    {
        var root = Path.Combine(Path.GetTempPath(), "mactatus-clip-" + Guid.NewGuid().ToString("N"));
        try
        {
            // 시험용 보호: 바이트를 뒤집는다(앱은 Windows 데이터 보호 API를 쓴다)
            static byte[] Flip(byte[] bytes) => bytes.Select(value => (byte)~value).ToArray();
            var disk = new ClipboardDisk(root, Flip, Flip);
            var item = ClipboardItem.FromText("비밀 아닌 글", Fixtures.Now);
            disk.Save([item]);
            var raw = File.ReadAllBytes(Path.Combine(root, "history.dat"));
            Check.True(!System.Text.Encoding.UTF8.GetString(raw).Contains("비밀 아닌 글", StringComparison.Ordinal), "파일에 글이 그대로 남지 않음");
            Check.Equal("비밀 아닌 글", disk.Load().Single().Text, "다시 읽기");

            var name = Check.NotNull(disk.SaveImage([1, 2, 3]), "그림 저장");
            Check.Sequence([1, 2, 3], Check.NotNull(disk.LoadImage(name), "그림 읽기").Select(value => (int)value), "그림 내용");
            Check.Null(disk.LoadImage(@"..\settings.json"), "폴더 밖 이름은 거부");
            disk.Discard([ClipboardItem.FromImage(name, "h", Fixtures.Now)]);
            Check.Null(disk.LoadImage(name), "지운 그림");
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }

    [Test]
    public static void BluetoothNamesAndKinds()
    {
        Check.Equal("Galaxy Buds3 Pro", new BluetoothDeviceInfo(1, "홍길동의 Galaxy Buds3 Pro", BluetoothKind.Headphones, null).ShortName, "한국어 이름");
        Check.Equal("AirPods", new BluetoothDeviceInfo(1, "Kim's AirPods", BluetoothKind.Headphones, null).ShortName, "영어 이름");
        Check.Equal("WH-1000XM5", new BluetoothDeviceInfo(1, "WH-1000XM5", BluetoothKind.Headphones, null).ShortName, "그대로");
        Check.Equal("AA:BB:CC:DD:EE:FF", BluetoothDeviceInfo.FormatAddress(0xAABBCCDDEEFF), "주소");
        // 0x240404: 오디오(0x04) · 착용형 헤드셋(0x01)
        Check.Equal(BluetoothKind.Headphones, BluetoothDeviceInfo.KindFrom(0x240404, "Unknown"), "헤드셋");
        Check.Equal(BluetoothKind.Speaker, BluetoothDeviceInfo.KindFrom(0x240414, "Box"), "스피커(0x05)");
        Check.Equal(BluetoothKind.Keyboard, BluetoothDeviceInfo.KindFrom(0x000540, "K380"), "키보드");
        Check.Equal(BluetoothKind.Mouse, BluetoothDeviceInfo.KindFrom(0x000580, "M720"), "마우스");
        Check.Equal(BluetoothKind.Headphones, BluetoothDeviceInfo.KindFrom(0, "Galaxy Buds2"), "이름으로");
        Check.Null(BluetoothDeviceInfo.ValidBattery(0), "0은 모름");
        Check.Equal(55, BluetoothDeviceInfo.ValidBattery(55), "배터리");
    }

    [Test]
    public static void WinRTParameterizedGuids()
    {
        // Windows SDK 헤더(windows.foundation.collections.h 등)에 적힌 값
        Check.Equal(new Guid("e2fcc7c1-3bfc-5a0b-b2b0-72e769d1cb7e"),
            WinRTGuid.FromSignature(WinRTGuid.Parameterized(new Guid("faa585ea-6214-4217-afda-7f46de5869b3"), "string")), "IIterable<String>");
        Check.Equal(new Guid("98b9acc1-4b56-532e-ac73-03d5291cca90"),
            WinRTGuid.FromSignature(WinRTGuid.Parameterized(new Guid("913337e9-11a1-4345-a3a2-4e7f956e222d"), "string")), "IVector<String>");
        Check.Equal(new Guid("cdb5efb3-5788-509d-9be1-71ccb8a3362a"),
            WinRTGuid.FromSignature(WinRTGuid.Parameterized(new Guid("9fc2b0bb-e446-44e2-aa61-9cab8f636af2"), "b1")), "IAsyncOperation<Boolean>");
        Check.Equal("rc(Windows.Media.Control.CurrentSessionChangedEventArgs;{6969cb39-0bfa-5fe0-8d73-09cc5e5408e1})",
            WinRTGuid.RuntimeClass("Windows.Media.Control.CurrentSessionChangedEventArgs", new Guid("6969CB39-0BFA-5FE0-8D73-09CC5E5408E1")), "런타임 클래스 서명은 소문자");
    }
}

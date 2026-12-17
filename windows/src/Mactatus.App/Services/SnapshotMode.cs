using System.Globalization;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Mactatus.App.Metrics;
using Mactatus.App.Tray;
using Mactatus.App.UI;
using Mactatus.Core.Metrics;
using Mactatus.Core.Settings;
using Mactatus.Core.Usage;
using Mactatus.Core.Usage.Claude;
using Mactatus.Core.Usage.Codex;
using Mactatus.Core.Usage.Gemini;

namespace Mactatus.App.Services;

/// <summary>
/// <c>Mactatus.exe --snapshot 폴더</c>: 한 번 조회·측정한 뒤 사용량·시스템 창, 빈 상태, 설정 창,
/// 알림 영역 아이콘을 라이트·다크로 PNG(2배 배율)에 저장하고 끝낸다. 알림 영역을 열지 않고 화면을 확인할 때 쓴다.
/// 같은 폴더에 측정값 요약(summary.txt)도 남긴다(토큰·주소는 넣지 않는다).
/// </summary>
internal static class SnapshotMode
{
    private const double Dpi = 192;

    public static async Task RunAsync(string folder)
    {
        Directory.CreateDirectory(folder);
        var app = Application.Current;
        var settings = AppSettings.Load();

        var usage = new UsageStore(
            [new ClaudeProvider(() => settings.ClaudeCliRefresh), new CodexProvider(), new GeminiProvider()],
            settings.IsEnabled,
            () => TimeSpan.FromMinutes(settings.RefreshMinutes));
        var refresh = usage.RefreshAsync(force: true);

        // 비율 값은 두 번 재야 나오므로 1초 간격으로 몇 번 잰다
        var history = new MetricsHistory();
        SystemSnapshot? latest = null;
        using (var sampler = new MetricsSampler())
        {
            sampler.Prime(settings.ProcessCount);
            for (var round = 0; round < 4; round++)
            {
                await Task.Delay(TimeSpan.FromSeconds(1));
                latest = sampler.Sample(detailed: true, settings.ProcessCount);
                history.Append(latest);
            }
        }
        await refresh;
        var now = DateTimeOffset.Now;
        await File.WriteAllTextAsync(Path.Combine(folder, "summary.txt"), Summary(usage, latest, now), new UTF8Encoding(true));

        // 서비스를 모두 끈 상태. 앱에서처럼 한 번 조회를 마쳐야 "불러오는 중"이 아니라 "방금 업데이트"로 보인다
        var empty = new UsageStore([], _ => false, () => TimeSpan.FromMinutes(3));
        await empty.RefreshAsync();
        foreach (var (name, mode, taskbar) in new[]
        {
            ("light", ThemeMode.Light, TrayIconRenderer.LightLook),
            ("dark", ThemeMode.Dark, TrayIconRenderer.DarkLook),
        })
        {
            app.ThemeMode = mode;
            await Idle();

            // 테마를 바꾼 뒤에 새로 만들어야 새 색을 쓴다
            var usageView = new UsageFlyoutView(usage);
            usageView.Update(now);
            await SaveAsync(Flyout(usageView), Path.Combine(folder, $"usage-{name}.png"));

            var emptyView = new UsageFlyoutView(empty);
            emptyView.Update(now);
            await SaveAsync(Flyout(emptyView), Path.Combine(folder, $"usage-empty-{name}.png"));

            var systemView = new SystemFlyoutView();
            systemView.Update(latest, history, settings.ProcessCount);
            await SaveAsync(Flyout(systemView), Path.Combine(folder, $"system-{name}.png"));

            foreach (var page in Enum.GetValues<SettingsView.Page>())
            {
                var view = new SettingsView(settings, page) { Width = 760, Height = 580 };
                view.SetResourceReference(Panel.BackgroundProperty, Theme.WindowBase);
                await SaveAsync(view, Path.Combine(folder, $"settings-{page.ToString().ToLowerInvariant()}-{name}.png"));
            }

            SaveTrayIcons(Path.Combine(folder, $"tray-{name}.png"), taskbar, name == "light");
        }
    }

    /// <summary>창과 같은 모양(둥근 모서리 · 테두리 · 아크릴 대신 그 기본색).</summary>
    private static Border Flyout(FrameworkElement content)
    {
        var frame = new Border
        {
            Child = content,
            Width = FlyoutWindow.ContentWidth,
            CornerRadius = new CornerRadius(8),
            BorderThickness = new Thickness(1),
            Background = new SolidColorBrush(Theme.ColorResource(Theme.AcrylicColor) ?? (Theme.IsDark() ? Color.FromRgb(0x2C, 0x2C, 0x2C) : Color.FromRgb(0xF9, 0xF9, 0xF9))),
        };
        frame.SetResourceReference(Border.BorderBrushProperty, Theme.FlyoutStroke);
        return frame;
    }

    /// <summary>
    /// 화면 밖의 보이지 않는 창에 넣어 테마 스타일이 적용되게 한 뒤 2배 배율로 저장한다.
    /// </summary>
    private static async Task SaveAsync(FrameworkElement element, string path)
    {
        var host = new Window
        {
            WindowStyle = WindowStyle.None,
            ResizeMode = ResizeMode.NoResize,
            ShowInTaskbar = false,
            ShowActivated = false,
            SizeToContent = SizeToContent.WidthAndHeight,
            Left = -10000,
            Top = -10000,
            Content = element,
        };
        host.Show();
        try
        {
            await Idle();
            element.UpdateLayout();
            var width = (int)Math.Ceiling(element.ActualWidth * Dpi / 96);
            var height = (int)Math.Ceiling(element.ActualHeight * Dpi / 96);
            if (width <= 0 || height <= 0) return;
            var bitmap = new RenderTargetBitmap(width, height, Dpi, Dpi, PixelFormats.Pbgra32);
            bitmap.Render(element);
            Save(bitmap, path);
        }
        finally
        {
            host.Close();
        }
    }

    /// <summary>알림 영역 아이콘 모음(32픽셀 = 200% 배율): 사용량 게이지 4단계 · 숫자, 시스템 그래프 · 숫자 · 아이콘.</summary>
    private static void SaveTrayIcons(string path, TrayIconRenderer.Look look, bool light)
    {
        const int size = 32;
        const int gap = 16;
        var wave = Enumerable.Range(0, 30).Select(index => 0.45 + 0.35 * Math.Sin(index / 3.0)).ToList();
        var icons = new List<BitmapSource>
        {
            TrayIconRenderer.UsageIcon(UsageIconStyle.Gauge, null, look, size),
            TrayIconRenderer.UsageIcon(UsageIconStyle.Gauge, 30, look, size),
            TrayIconRenderer.UsageIcon(UsageIconStyle.Gauge, 75, look, size),
            TrayIconRenderer.UsageIcon(UsageIconStyle.Gauge, 95, look, size),
            TrayIconRenderer.UsageIcon(UsageIconStyle.Number, 42, look, size),
            TrayIconRenderer.UsageIcon(UsageIconStyle.Number, 100, look, size),
            TrayIconRenderer.SystemIcon(SystemIconStyle.Graph, wave[^1], wave, look, size),
            TrayIconRenderer.SystemIcon(SystemIconStyle.Number, 0.07, wave, look, size),
            TrayIconRenderer.SystemIcon(SystemIconStyle.Icon, null, wave, look, size),
        };
        var width = gap + icons.Count * (size + gap);
        var height = size + gap * 2;
        var visual = new DrawingVisual();
        using (var context = visual.RenderOpen())
        {
            // 작업 표시줄 바탕색(Windows 11 기본값)
            var background = light ? Color.FromRgb(0xEE, 0xEE, 0xEE) : Color.FromRgb(0x1C, 0x1C, 0x1C);
            context.DrawRectangle(new SolidColorBrush(background), null, new Rect(0, 0, width, height));
            for (var index = 0; index < icons.Count; index++)
                context.DrawImage(icons[index], new Rect(gap + index * (size + gap), gap, size, size));
        }
        var bitmap = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        bitmap.Render(visual);
        Save(bitmap, path);
    }

    private static void Save(BitmapSource bitmap, string path)
    {
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using var stream = File.Create(path);
        encoder.Save(stream);
    }

    /// <summary>레이아웃·스타일 적용이 끝날 때까지 기다린다.</summary>
    private static async Task Idle() => await Dispatcher.Yield(DispatcherPriority.ApplicationIdle);

    /// <summary>조회·측정 결과 요약. 토큰·이메일·IP 주소는 넣지 않는다.</summary>
    private static string Summary(UsageStore usage, SystemSnapshot? snapshot, DateTimeOffset now)
    {
        var text = new StringBuilder();
        text.AppendLine(CultureInfo.InvariantCulture, $"Mactatus Windows 스냅숏 {now:yyyy-MM-dd HH:mm:ss}");
        text.AppendLine(CultureInfo.InvariantCulture, $"Windows {Environment.OSVersion.Version}, .NET {Environment.Version}, 논리 프로세서 {Environment.ProcessorCount}개");
        text.AppendLine();
        text.AppendLine("[AI 사용량]");
        foreach (var id in ProviderIds.All)
        {
            var state = usage.State(id);
            if (state is null)
            {
                text.AppendLine(CultureInfo.InvariantCulture, $"{id.DisplayName()}: 꺼져 있음");
                continue;
            }
            if (state.Snapshot is { } result)
            {
                var windows = string.Join(" · ", result.Windows.Select(window =>
                    $"{window.Title} {window.UsedPercent:0.#}%" + (UsageFormat.ResetText(window.ResetsAt, now) is { } reset ? $"({reset})" : "")));
                text.AppendLine(CultureInfo.InvariantCulture, $"{id.DisplayName()}: {result.Source}{(result.Plan is { } plan ? $" · {plan}" : "")} · {windows}");
                foreach (var note in result.Notes) text.AppendLine(CultureInfo.InvariantCulture, $"  참고: {note}");
            }
            if (state.Issue is { } issue) text.AppendLine(CultureInfo.InvariantCulture, $"{id.DisplayName()}: {issue.Kind} · {issue.Message}");
        }
        text.AppendLine();
        text.AppendLine("[시스템]");
        if (snapshot is null)
        {
            text.AppendLine("측정값 없음");
            return text.ToString();
        }
        if (snapshot.Cpu is { } cpu)
        {
            var kinds = cpu.Cores.GroupBy(core => core.Kind).Select(group => $"{group.Key} {group.Count()}");
            // 코어별 값이 없으면 성능 카운터 대신 GetSystemTimes로 잰 것
            var cores = cpu.Cores.Count > 0 ? $"코어 {string.Join(", ", kinds)}" : "성능 카운터 없음 · GetSystemTimes로 대신 잼";
            text.AppendLine(CultureInfo.InvariantCulture, $"CPU {MetricsFormat.Percent(cpu.Total)} (사용자 {MetricsFormat.Percent(cpu.User)} · 시스템 {MetricsFormat.Percent(cpu.System)}) · {cores}");
        }
        else text.AppendLine("CPU: 성능 카운터를 읽지 못함");
        if (snapshot.Memory is { } memory)
            text.AppendLine(CultureInfo.InvariantCulture, $"메모리 {MetricsFormat.Memory(memory.Used)} / {MetricsFormat.Memory(memory.Total)} · 커밋됨 {MetricsFormat.Memory(memory.Committed)} / {MetricsFormat.Memory(memory.CommitLimit)} · 캐시됨 {MetricsFormat.Memory(memory.Cached)}");
        text.AppendLine(snapshot.Gpu is { } gpu ? $"GPU {MetricsFormat.Percent(gpu)}" : "GPU: 성능 카운터 없음");
        if (snapshot.Disk is { } disk)
            text.AppendLine(CultureInfo.InvariantCulture, $"디스크 {disk.VolumeName} {MetricsFormat.Storage(disk.Available)} 남음 / {MetricsFormat.Storage(disk.Total)} · 읽기 {MetricsFormat.Rate(disk.ReadRate)} · 쓰기 {MetricsFormat.Rate(disk.WriteRate)}");
        if (snapshot.Network is { } network)
            text.AppendLine(CultureInfo.InvariantCulture, $"네트워크 {network.InterfaceName} · 받기 {MetricsFormat.BitRate(network.DownRate)} · 보내기 {MetricsFormat.BitRate(network.UpRate)}");
        else text.AppendLine("네트워크: 연결된 인터페이스 없음");
        if (snapshot.Battery is { } battery)
            text.AppendLine(CultureInfo.InvariantCulture, $"배터리 {battery.Percent}% · 충전 {battery.IsCharging} · 전원 {battery.OnAC} · 남은 시간 {battery.MinutesRemaining?.ToString(CultureInfo.InvariantCulture) ?? "-"}분 · 충전 횟수 {battery.CycleCount?.ToString(CultureInfo.InvariantCulture) ?? "-"} · 최대 용량 {(battery.Health is { } health ? MetricsFormat.Percent(health) : "-")} · 전력 {battery.Watts?.ToString("0.0", CultureInfo.InvariantCulture) ?? "-"}W · 절약 {battery.BatterySaver}");
        else text.AppendLine("배터리 없음");
        foreach (var process in snapshot.Processes)
            text.AppendLine(CultureInfo.InvariantCulture, $"  {process.Name} ({process.Key}, {process.ProcessCount}개) {process.CpuPercent:0.0}%");
        return text.ToString();
    }
}

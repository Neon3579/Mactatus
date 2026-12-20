using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using Mactatus.App.Services;
using Mactatus.Core.Metrics;

namespace Mactatus.App.UI;

/// <summary>
/// 시스템 리소스 창의 내용. 1초마다 바뀌므로 화면 요소는 한 번만 만들고 값만 바꾼다
/// (키보드 포커스가 버튼에서 사라지지 않게).
/// </summary>
internal sealed class SystemFlyoutView : Border
{
    private const int MaxProcesses = 10;

    private readonly TextBlock waiting;

    private readonly Border cpuCard;
    private readonly TextBlock cpuValue;
    private readonly TextBlock cpuDetail;
    private readonly Sparkline cpuGraph = new();
    private readonly CoreBars coreBars = new() { Margin = new Thickness(0, 8, 0, 0) };
    private readonly StackPanel processList = new() { Margin = new Thickness(0, 8, 0, 0) };
    private readonly List<ProcessRow> processRows = [];

    private readonly Border memoryCard;
    private readonly TextBlock memoryValue;
    private readonly FractionBar memoryBar = new() { Margin = new Thickness(0, 6, 0, 6) };
    private readonly TextBlock memoryDetail;

    private readonly Grid pair = new() { Margin = new Thickness(0, 0, 0, 8) };
    private readonly Border gpuCard;
    private readonly TextBlock gpuValue;
    private readonly Sparkline gpuGraph = new() { Height = 24 };
    private readonly Border networkCard;
    private readonly TextBlock networkDown;
    private readonly TextBlock networkUp;
    private readonly TextBlock networkName;

    private readonly Border diskCard;
    private readonly TextBlock diskValue;
    private readonly TextBlock diskName;
    private readonly FractionBar diskBar = new() { Margin = new Thickness(0, 6, 0, 6) };
    private readonly TextBlock diskDetail;

    private readonly Border batteryCard;
    private readonly TextBlock batteryValue;
    private readonly TextBlock batteryState;
    private readonly FractionBar batteryBar = new() { Margin = new Thickness(0, 6, 0, 6) };
    private readonly TextBlock batteryDetail;

    public SystemFlyoutView()
    {
        Padding = new Thickness(16, 14, 16, 12);
        var root = new StackPanel();

        var title = Theme.Text("시스템", Theme.Body, strong: true);
        title.Margin = new Thickness(0, 0, 0, 10);
        root.Children.Add(title);

        waiting = Theme.Text("측정하는 중…", Theme.Body, Theme.TextSecondary);
        waiting.Margin = new Thickness(0, 12, 0, 12);
        root.Children.Add(waiting);

        // CPU
        var cpu = new StackPanel();
        cpu.Children.Add(Header("CPU", out cpuDetail, out cpuValue));
        cpuGraph.Margin = new Thickness(0, 6, 0, 0);
        cpu.Children.Add(cpuGraph);
        cpu.Children.Add(coreBars);
        for (var index = 0; index < MaxProcesses; index++)
        {
            var row = new ProcessRow();
            processRows.Add(row);
            processList.Children.Add(row.Root);
        }
        cpu.Children.Add(processList);
        cpuCard = Spaced(Theme.Card(cpu));
        root.Children.Add(cpuCard);

        // 메모리
        var memory = new StackPanel();
        memory.Children.Add(Header("메모리", out _, out memoryValue));
        memory.Children.Add(memoryBar);
        memoryDetail = Theme.Number("", Theme.Caption, Theme.TextSecondary);
        memoryDetail.TextWrapping = TextWrapping.Wrap;
        memory.Children.Add(memoryDetail);
        memoryCard = Spaced(Theme.Card(memory));
        root.Children.Add(memoryCard);

        // GPU · 네트워크(나란히)
        var gpu = new StackPanel();
        gpu.Children.Add(Header("GPU", out _, out gpuValue));
        gpuGraph.Margin = new Thickness(0, 6, 0, 0);
        gpu.Children.Add(gpuGraph);
        gpuCard = Theme.Card(gpu);

        var network = new StackPanel();
        network.Children.Add(Theme.Text("네트워크", Theme.Body, strong: true));
        networkDown = Theme.Number("", Theme.Caption);
        networkUp = Theme.Number("", Theme.Caption);
        network.Children.Add(Arrow(Theme.GlyphDown, networkDown, "받기"));
        network.Children.Add(Arrow(Theme.GlyphUp, networkUp, "보내기"));
        networkName = Theme.Text("", Theme.Caption - 1, Theme.TextSecondary);
        networkName.TextWrapping = TextWrapping.NoWrap;
        networkName.TextTrimming = TextTrimming.CharacterEllipsis;
        network.Children.Add(networkName);
        networkCard = Theme.Card(network);

        pair.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        pair.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(8) });
        pair.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        pair.Children.Add(gpuCard);
        Grid.SetColumn(networkCard, 2);
        pair.Children.Add(networkCard);
        root.Children.Add(pair);

        // 디스크
        var disk = new StackPanel();
        disk.Children.Add(Header("디스크", out diskName, out diskValue));
        disk.Children.Add(diskBar);
        diskDetail = Theme.Number("", Theme.Caption, Theme.TextSecondary);
        diskDetail.TextWrapping = TextWrapping.Wrap;
        disk.Children.Add(diskDetail);
        diskCard = Spaced(Theme.Card(disk));
        root.Children.Add(diskCard);

        // 배터리
        var battery = new StackPanel();
        battery.Children.Add(Header("배터리", out batteryState, out batteryValue));
        battery.Children.Add(batteryBar);
        batteryDetail = Theme.Text("", Theme.Caption, Theme.TextSecondary);
        battery.Children.Add(batteryDetail);
        batteryCard = Spaced(Theme.Card(battery));
        root.Children.Add(batteryCard);

        root.Children.Add(Theme.DividerLine(4));
        var taskManager = Theme.TextButton("작업 관리자 열기", (_, _) => TaskManagerRequested?.Invoke());
        var settings = Theme.TextButton("설정…", (_, _) => SettingsRequested?.Invoke());
        var footer = new DockPanel { LastChildFill = false };
        DockPanel.SetDock(settings, Dock.Right);
        footer.Children.Add(taskManager);
        footer.Children.Add(settings);
        root.Children.Add(footer);

        Child = root;
        Update(null, new MetricsHistory(), 0);
    }

    public event Action? TaskManagerRequested;
    public event Action? SettingsRequested;

    public void Update(SystemSnapshot? snapshot, MetricsHistory history, int processCount)
    {
        var cpu = snapshot?.Cpu;
        waiting.Visibility = cpu is null ? Visibility.Visible : Visibility.Collapsed;

        // CPU
        cpuCard.Visibility = Show(cpu is not null);
        if (cpu is not null)
        {
            cpuValue.Text = MetricsFormat.Percent(cpu.Total);
            cpuDetail.Text = $"사용자 {MetricsFormat.Percent(cpu.User)} · 시스템 {MetricsFormat.Percent(cpu.System)}";
            cpuGraph.Show(history.Cpu, Theme.Status(cpu.Total));
            coreBars.Cores = cpu.Cores;
            coreBars.Visibility = Show(cpu.Cores.Count > 0);
        }
        var processes = snapshot?.Processes ?? [];
        var shown = Math.Min(Math.Min(processCount, MaxProcesses), processes.Count);
        for (var index = 0; index < processRows.Count; index++)
            processRows[index].Show(index < shown ? processes[index] : null);
        processList.Visibility = Show(shown > 0);

        // 메모리
        var memory = snapshot?.Memory;
        memoryCard.Visibility = Show(memory is not null);
        if (memory is not null)
        {
            memoryValue.Text = $"{MetricsFormat.Memory(memory.Used)} / {MetricsFormat.Memory(memory.Total)}";
            memoryBar.Show(memory.UsedFraction, Theme.Status(memory.UsedFraction));
            var parts = new List<string> { $"사용 중 {MetricsFormat.Percent(memory.UsedFraction)}" };
            if (memory.CommitLimit > 0) parts.Add($"커밋됨 {MetricsFormat.Memory(memory.Committed)} / {MetricsFormat.Memory(memory.CommitLimit)}");
            if (memory.Cached > 0) parts.Add($"캐시됨 {MetricsFormat.Memory(memory.Cached)}");
            memoryDetail.Text = string.Join(" · ", parts);
        }

        // GPU · 네트워크
        var gpu = snapshot?.Gpu;
        var network = snapshot?.Network;
        gpuCard.Visibility = Show(gpu is not null);
        networkCard.Visibility = Show(network is not null);
        pair.Visibility = Show(gpu is not null || network is not null);
        // 하나만 있으면 한 줄을 다 쓴다
        Grid.SetColumnSpan(gpuCard, network is null ? 3 : 1);
        Grid.SetColumn(networkCard, gpu is null ? 0 : 2);
        Grid.SetColumnSpan(networkCard, gpu is null ? 3 : 1);
        if (gpu is { } gpuUsage)
        {
            gpuValue.Text = MetricsFormat.Percent(gpuUsage);
            gpuGraph.Show(history.Gpu, Theme.Status(gpuUsage));
        }
        if (network is not null)
        {
            networkDown.Text = MetricsFormat.BitRate(network.DownRate);
            networkUp.Text = MetricsFormat.BitRate(network.UpRate);
            networkName.Text = string.Join(" · ", new[] { network.InterfaceName, network.Address }.Where(part => !string.IsNullOrEmpty(part)));
            networkName.ToolTip = networkName.Text;
        }

        // 디스크
        var disk = snapshot?.Disk;
        diskCard.Visibility = Show(disk is not null);
        if (disk is not null)
        {
            diskName.Text = disk.VolumeName;
            diskValue.Text = $"{MetricsFormat.Storage(disk.Available)} 남음";
            diskBar.Show(disk.UsedFraction, Theme.Status(disk.UsedFraction));
            diskDetail.Text = $"전체 {MetricsFormat.Storage(disk.Total)} · 읽기 {MetricsFormat.Rate(disk.ReadRate)} · 쓰기 {MetricsFormat.Rate(disk.WriteRate)}";
        }

        // 배터리
        var battery = snapshot?.Battery;
        batteryCard.Visibility = Show(battery is not null);
        if (battery is not null)
        {
            batteryValue.Text = $"{battery.Percent}%";
            batteryState.Text = BatteryState(battery);
            batteryBar.Show(battery.Percent / 100.0, battery.Percent <= 20 && !battery.OnAC ? Theme.Critical : Theme.Success);
            batteryDetail.Text = string.Join(" · ", BatteryDetails(battery));
            batteryDetail.Visibility = Show(batteryDetail.Text.Length > 0);
        }
    }

    internal static string BatteryState(BatteryReading battery)
    {
        var state = battery.IsCharging ? "충전 중"
            : battery.OnAC ? "전원 연결됨"
            : battery.MinutesRemaining is { } minutes ? $"{MetricsFormat.Duration(minutes)} 남음"
            : "배터리 사용 중";
        return battery.BatterySaver ? $"{state} · 에너지 절약" : state;
    }

    internal static IEnumerable<string> BatteryDetails(BatteryReading battery)
    {
        if (battery.Health is { } health) yield return $"최대 용량 {MetricsFormat.Percent(health)}";
        if (battery.CycleCount is { } cycles) yield return $"충전 {cycles}회";
        if (battery.Watts is { } watts && Math.Abs(watts) >= 0.1)
        {
            var value = Math.Abs(watts).ToString("0.0", CultureInfo.InvariantCulture);
            if (watts < 0 && !battery.OnAC) yield return $"소비 {value}W";
            else if (watts > 0 && battery.IsCharging) yield return $"충전 {value}W";
        }
    }

    private static Visibility Show(bool visible) => visible ? Visibility.Visible : Visibility.Collapsed;

    private static Border Spaced(Border card)
    {
        card.Margin = new Thickness(0, 0, 0, 8);
        return card;
    }

    /// <summary>카드 제목 줄: 이름 · 보조 설명 · 값(오른쪽).</summary>
    internal static DockPanel Header(string title, out TextBlock detail, out TextBlock value)
    {
        var panel = new DockPanel { LastChildFill = true };
        value = Theme.Number("", Theme.Body, strong: true);
        value.VerticalAlignment = VerticalAlignment.Bottom;
        value.Margin = new Thickness(8, 0, 0, 0);
        DockPanel.SetDock(value, Dock.Right);
        panel.Children.Add(value);
        var name = Theme.Text(title, Theme.Body, strong: true);
        name.VerticalAlignment = VerticalAlignment.Bottom;
        DockPanel.SetDock(name, Dock.Left);
        panel.Children.Add(name);
        detail = Theme.Text("", Theme.Caption, Theme.TextSecondary);
        detail.TextWrapping = TextWrapping.NoWrap;
        detail.TextTrimming = TextTrimming.CharacterEllipsis;
        detail.VerticalAlignment = VerticalAlignment.Bottom;
        detail.Margin = new Thickness(6, 0, 0, 1);
        panel.Children.Add(detail);
        return panel;
    }

    internal static StackPanel Arrow(string glyph, TextBlock value, string name)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 2, 0, 0) };
        var icon = Theme.Glyph(glyph, 12, Theme.TextSecondary);
        icon.Margin = new Thickness(0, 0, 6, 0);
        row.Children.Add(icon);
        System.Windows.Automation.AutomationProperties.SetName(value, name);
        row.Children.Add(value);
        return row;
    }

    /// <summary>CPU를 많이 쓰는 프로그램 한 줄(아이콘 · 이름 · 사용률).</summary>
    internal sealed class ProcessRow
    {
        private readonly Image icon = new() { Width = 16, Height = 16, Margin = new Thickness(0, 0, 8, 0) };
        private readonly TextBlock fallback = Theme.Glyph(Theme.GlyphApp, 14, Theme.TextSecondary);
        private readonly TextBlock name = Theme.Text("", Theme.Caption);
        private readonly TextBlock value = Theme.Number("", Theme.Caption, Theme.TextSecondary);
        private string? path;

        public ProcessRow()
        {
            fallback.Width = 16;
            fallback.Margin = new Thickness(0, 0, 8, 0);
            fallback.TextAlignment = TextAlignment.Center;
            name.TextWrapping = TextWrapping.NoWrap;
            name.TextTrimming = TextTrimming.CharacterEllipsis;
            name.VerticalAlignment = VerticalAlignment.Center;
            value.Margin = new Thickness(8, 0, 0, 0);
            value.VerticalAlignment = VerticalAlignment.Center;
            DockPanel.SetDock(icon, Dock.Left);
            DockPanel.SetDock(fallback, Dock.Left);
            DockPanel.SetDock(value, Dock.Right);
            Root = new DockPanel { LastChildFill = true, Margin = new Thickness(0, 2, 0, 2) };
            Root.Children.Add(icon);
            Root.Children.Add(fallback);
            Root.Children.Add(value);
            Root.Children.Add(name);
        }

        public DockPanel Root { get; }

        public void Show(ProcessReading? process)
        {
            Root.Visibility = process is null ? Visibility.Collapsed : Visibility.Visible;
            if (process is null) return;
            name.Text = process.ProcessCount > 1 ? $"{process.Name} ({process.ProcessCount})" : process.Name;
            name.ToolTip = process.ExecutablePath ?? process.Name;
            value.Text = process.CpuPercent.ToString("0.0", CultureInfo.InvariantCulture) + "%";
            if (path != process.ExecutablePath || icon.Source is null)
            {
                path = process.ExecutablePath;
                icon.Source = ProcessIcons.Get(path);
            }
            var hasIcon = icon.Source is not null;
            icon.Visibility = hasIcon ? Visibility.Visible : Visibility.Collapsed;
            fallback.Visibility = hasIcon ? Visibility.Collapsed : Visibility.Visible;
        }
    }
}

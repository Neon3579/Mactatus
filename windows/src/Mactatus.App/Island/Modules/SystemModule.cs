using System.Windows;
using System.Windows.Controls;
using Mactatus.App.UI;
using Mactatus.Core.Metrics;

namespace Mactatus.App.Island.Modules;

/// <summary>시스템 리소스 탭. 탭이 보이는 동안만 1초마다 자세히 잰다(<see cref="DetailChanged"/>).</summary>
internal sealed class SystemModule : IslandModule
{
    private readonly SystemIslandView view = new();

    public override string Title => "시스템";
    public override string Glyph => IslandStyle.GlyphSystem;
    public override FrameworkElement Expanded => view;

    /// <summary>자세한 측정이 필요함(true)·필요 없음(false).</summary>
    public event Action<bool>? DetailChanged;

    public event Action? TaskManagerRequested;

    public SystemModule() => view.TaskManagerRequested += () => TaskManagerRequested?.Invoke();

    public bool IsShowing => Host?.SelectedTab == this;

    public void Update(SystemSnapshot? snapshot, MetricsHistory history, int processCount)
    {
        if (IsShowing) view.Update(snapshot, history, processCount);
    }

    /// <summary>탭을 열기 전에 마지막 값으로 채워 둔다(처음부터 맞는 높이로 펼쳐지게).</summary>
    public void Prepare(SystemSnapshot? snapshot, MetricsHistory history, int processCount) => view.Update(snapshot, history, processCount);

    public override void TabShown() => DetailChanged?.Invoke(true);

    public override void TabHidden() => DetailChanged?.Invoke(false);
}

/// <summary>펼친 아일랜드의 시스템 리소스: 왼쪽 CPU, 오른쪽 메모리·GPU·네트워크·디스크·배터리.</summary>
internal sealed class SystemIslandView : StackPanel
{
    private const int MaxProcesses = 5;

    private readonly TextBlock waiting;
    private readonly Grid columns = new();

    private readonly TextBlock cpuValue;
    private readonly TextBlock cpuDetail;
    private readonly Sparkline cpuGraph = new() { Height = 36, Margin = new Thickness(0, 6, 0, 0) };
    private readonly CoreBars coreBars = new() { Margin = new Thickness(0, 8, 0, 0) };
    private readonly StackPanel processList = new() { Margin = new Thickness(0, 6, 0, 0) };
    private readonly List<SystemFlyoutView.ProcessRow> processRows = [];

    private readonly Border memoryCard;
    private readonly TextBlock memoryValue;
    private readonly FractionBar memoryBar = new() { Height = 4, Margin = new Thickness(0, 6, 0, 4) };
    private readonly TextBlock memoryDetail;

    private readonly Border gpuNetworkCard;
    private readonly DockPanel gpuRow;
    private readonly TextBlock gpuValue;
    private readonly Sparkline gpuGraph = new() { Height = 18, Margin = new Thickness(0, 4, 0, 6) };
    private readonly StackPanel networkRows;
    private readonly TextBlock networkDown;
    private readonly TextBlock networkUp;

    private readonly Border diskCard;
    private readonly TextBlock diskName;
    private readonly TextBlock diskValue;
    private readonly FractionBar diskBar = new() { Height = 4, Margin = new Thickness(0, 6, 0, 4) };
    private readonly TextBlock diskDetail;

    private readonly Border batteryCard;
    private readonly TextBlock batteryState;
    private readonly TextBlock batteryValue;
    private readonly FractionBar batteryBar = new() { Height = 4, Margin = new Thickness(0, 6, 0, 0) };

    public SystemIslandView()
    {
        waiting = Theme.Text("측정하는 중…", Theme.Body, Theme.TextSecondary);
        waiting.Margin = new Thickness(0, 8, 0, 8);
        Children.Add(waiting);

        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        // CPU
        var cpu = new StackPanel();
        cpu.Children.Add(SystemFlyoutView.Header("CPU", out cpuDetail, out cpuValue));
        cpu.Children.Add(cpuGraph);
        cpu.Children.Add(coreBars);
        for (var index = 0; index < MaxProcesses; index++)
        {
            var row = new SystemFlyoutView.ProcessRow();
            processRows.Add(row);
            processList.Children.Add(row.Root);
        }
        cpu.Children.Add(processList);
        var cpuCard = Theme.Card(cpu, 12);
        columns.Children.Add(cpuCard);

        var right = new StackPanel();
        Grid.SetColumn(right, 2);
        columns.Children.Add(right);

        // 메모리
        var memory = new StackPanel();
        memory.Children.Add(SystemFlyoutView.Header("메모리", out _, out memoryValue));
        memory.Children.Add(memoryBar);
        memoryDetail = IslandStyle.Line("", Theme.Caption - 1, Theme.TextSecondary);
        memory.Children.Add(memoryDetail);
        memoryCard = Spaced(Theme.Card(memory, 12));
        right.Children.Add(memoryCard);

        // GPU · 네트워크
        var gpuNetwork = new StackPanel();
        gpuRow = SystemFlyoutView.Header("GPU", out _, out gpuValue);
        gpuNetwork.Children.Add(gpuRow);
        gpuNetwork.Children.Add(gpuGraph);
        networkDown = Theme.Number("", Theme.Caption);
        networkUp = Theme.Number("", Theme.Caption);
        networkRows = new StackPanel { Orientation = Orientation.Horizontal };
        networkRows.Children.Add(Theme.Text("네트워크", Theme.Body, strong: true));
        var down = SystemFlyoutView.Arrow(Theme.GlyphDown, networkDown, "받기");
        down.Margin = new Thickness(10, 2, 0, 0);
        var up = SystemFlyoutView.Arrow(Theme.GlyphUp, networkUp, "보내기");
        up.Margin = new Thickness(10, 2, 0, 0);
        networkRows.Children.Add(down);
        networkRows.Children.Add(up);
        gpuNetwork.Children.Add(networkRows);
        gpuNetworkCard = Spaced(Theme.Card(gpuNetwork, 12));
        right.Children.Add(gpuNetworkCard);

        // 디스크
        var disk = new StackPanel();
        disk.Children.Add(SystemFlyoutView.Header("디스크", out diskName, out diskValue));
        disk.Children.Add(diskBar);
        diskDetail = IslandStyle.Line("", Theme.Caption - 1, Theme.TextSecondary);
        disk.Children.Add(diskDetail);
        diskCard = Spaced(Theme.Card(disk, 12));
        right.Children.Add(diskCard);

        // 배터리
        var battery = new StackPanel();
        battery.Children.Add(SystemFlyoutView.Header("배터리", out batteryState, out batteryValue));
        battery.Children.Add(batteryBar);
        batteryCard = Spaced(Theme.Card(battery, 12));
        right.Children.Add(batteryCard);
        Children.Add(columns);

        var taskManager = Theme.TextButton("작업 관리자 열기", (_, _) => TaskManagerRequested?.Invoke());
        taskManager.HorizontalAlignment = HorizontalAlignment.Left;
        taskManager.Margin = new Thickness(0, 10, 0, 0);
        Children.Add(taskManager);

        Update(null, new MetricsHistory(), 0);
    }

    public event Action? TaskManagerRequested;

    private static Border Spaced(Border card)
    {
        card.Margin = new Thickness(0, 0, 0, 8);
        return card;
    }

    private static Visibility Show(bool visible) => visible ? Visibility.Visible : Visibility.Collapsed;

    public void Update(SystemSnapshot? snapshot, MetricsHistory history, int processCount)
    {
        var cpu = snapshot?.Cpu;
        waiting.Visibility = Show(cpu is null);
        columns.Visibility = Show(cpu is not null);
        if (cpu is null) return;

        cpuValue.Text = MetricsFormat.Percent(cpu.Total);
        cpuDetail.Text = $"사용자 {MetricsFormat.Percent(cpu.User)} · 시스템 {MetricsFormat.Percent(cpu.System)}";
        cpuGraph.Show(history.Cpu, Theme.Status(cpu.Total));
        coreBars.Cores = cpu.Cores;
        coreBars.Visibility = Show(cpu.Cores.Count > 0);
        var processes = snapshot?.Processes ?? [];
        var shown = Math.Min(Math.Min(processCount, MaxProcesses), processes.Count);
        for (var index = 0; index < processRows.Count; index++) processRows[index].Show(index < shown ? processes[index] : null);
        processList.Visibility = Show(shown > 0);

        var memory = snapshot?.Memory;
        memoryCard.Visibility = Show(memory is not null);
        if (memory is not null)
        {
            memoryValue.Text = $"{MetricsFormat.Memory(memory.Used)} / {MetricsFormat.Memory(memory.Total)}";
            memoryBar.Show(memory.UsedFraction, Theme.Status(memory.UsedFraction));
            var parts = new List<string> { $"사용 중 {MetricsFormat.Percent(memory.UsedFraction)}" };
            if (memory.CommitLimit > 0) parts.Add($"커밋됨 {MetricsFormat.Memory(memory.Committed)}");
            if (memory.Cached > 0) parts.Add($"캐시됨 {MetricsFormat.Memory(memory.Cached)}");
            memoryDetail.Text = string.Join(" · ", parts);
        }

        var gpu = snapshot?.Gpu;
        var network = snapshot?.Network;
        gpuNetworkCard.Visibility = Show(gpu is not null || network is not null);
        gpuRow.Visibility = Show(gpu is not null);
        gpuGraph.Visibility = Show(gpu is not null);
        networkRows.Visibility = Show(network is not null);
        if (gpu is { } gpuUsage)
        {
            gpuValue.Text = MetricsFormat.Percent(gpuUsage);
            gpuGraph.Show(history.Gpu, Theme.Status(gpuUsage));
        }
        if (network is not null)
        {
            networkDown.Text = MetricsFormat.BitRate(network.DownRate);
            networkUp.Text = MetricsFormat.BitRate(network.UpRate);
        }

        var disk = snapshot?.Disk;
        diskCard.Visibility = Show(disk is not null);
        if (disk is not null)
        {
            diskName.Text = disk.VolumeName;
            diskValue.Text = $"{MetricsFormat.Storage(disk.Available)} 남음";
            diskBar.Show(disk.UsedFraction, Theme.Status(disk.UsedFraction));
            diskDetail.Text = $"읽기 {MetricsFormat.Rate(disk.ReadRate)} · 쓰기 {MetricsFormat.Rate(disk.WriteRate)}";
        }

        var battery = snapshot?.Battery;
        batteryCard.Visibility = Show(battery is not null);
        if (battery is not null)
        {
            batteryValue.Text = $"{battery.Percent}%";
            batteryState.Text = SystemFlyoutView.BatteryState(battery);
            batteryBar.Show(battery.Percent / 100.0, battery.Percent <= 20 && !battery.OnAC ? Theme.Critical : Theme.Success);
        }
    }
}

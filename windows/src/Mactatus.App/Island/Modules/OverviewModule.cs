using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using Mactatus.App.UI;
using Mactatus.Core.Island;
using Mactatus.Core.Metrics;
using Mactatus.Core.Usage;

namespace Mactatus.App.Island.Modules;

/// <summary>
/// 다른 알림이 없을 때의 미니: 왼쪽 AI 사용량(가장 빠듯한 한도), 오른쪽 CPU.
/// 왼쪽을 누르면 AI 사용량 탭, 오른쪽을 누르면 시스템 탭을 펼친다. 탭은 따로 없다.
/// </summary>
internal sealed class OverviewModule : IslandModule
{
    private readonly IslandModule usageTab;
    private readonly IslandModule systemTab;
    private readonly StackPanel root = new() { Orientation = Orientation.Horizontal };
    private readonly StackPanel usagePart = new() { Orientation = Orientation.Horizontal, Background = System.Windows.Media.Brushes.Transparent };
    private readonly StackPanel systemPart = new() { Orientation = Orientation.Horizontal, Background = System.Windows.Media.Brushes.Transparent };
    private readonly RingGauge ring = new() { Margin = new Thickness(0, 0, 6, 0) };
    private readonly TextBlock usageValue;
    private readonly TextBlock cpuValue;

    public OverviewModule(IslandModule usageTab, IslandModule systemTab)
    {
        this.usageTab = usageTab;
        this.systemTab = systemTab;
        usageValue = Theme.Number("", Theme.Caption + 1, strong: true);
        usageValue.MinWidth = 30;
        usageValue.VerticalAlignment = VerticalAlignment.Center;
        usagePart.Children.Add(ring);
        usagePart.Children.Add(usageValue);
        usagePart.Margin = new Thickness(0, 0, 18, 0);

        var cpuLabel = Theme.Text("CPU", Theme.Caption, Theme.TextSecondary, strong: true);
        cpuLabel.VerticalAlignment = VerticalAlignment.Center;
        cpuLabel.Margin = new Thickness(0, 0, 6, 0);
        cpuValue = Theme.Number("…", Theme.Caption + 1, strong: true);
        cpuValue.MinWidth = 30;
        cpuValue.TextAlignment = TextAlignment.Right;
        cpuValue.VerticalAlignment = VerticalAlignment.Center;
        systemPart.Children.Add(cpuLabel);
        systemPart.Children.Add(cpuValue);

        root.Children.Add(usagePart);
        root.Children.Add(systemPart);
        root.VerticalAlignment = VerticalAlignment.Center;
        usagePart.Visibility = Visibility.Collapsed;
    }

    public override string Title => "요약";
    public override string Glyph => IslandStyle.GlyphUsage;
    public override bool HasTab => false;

    protected override (FrameworkElement View, int Priority)? CompactContent => (root, IslandPriority.Overview);

    /// <summary>값을 바꾼다(사용량 조회·측정이 끝날 때마다).</summary>
    public void Update(UsageStore? usage, SystemSnapshot? snapshot)
    {
        var headline = usage?.Headline;
        if (headline is { } value)
        {
            var fraction = value.Window.UsedPercent / 100;
            ring.Show(fraction, Theme.Status(fraction));
            usageValue.Text = $"{(int)Math.Round(value.Window.UsedPercent, MidpointRounding.AwayFromZero)}%";
            usagePart.Visibility = Visibility.Visible;
            AutomationProperties.SetName(usagePart, $"AI 사용량 {usageValue.Text}, {value.Provider.DisplayName()} {value.Window.Title}");
        }
        else
        {
            usagePart.Visibility = Visibility.Collapsed;
        }
        cpuValue.Text = snapshot?.Cpu is { } cpu ? MetricsFormat.Percent(cpu.Total) : "…";
        AutomationProperties.SetName(systemPart, $"CPU {cpuValue.Text}");
        AutomationProperties.SetName(root, string.Join(", ", new[] { usagePart.Visibility == Visibility.Visible ? AutomationProperties.GetName(usagePart) : null, AutomationProperties.GetName(systemPart) }.Where(part => part is not null)));
    }

    public override void CompactClicked(MouseButtonEventArgs e)
    {
        // 왼쪽(사용량)을 눌렀는지는 누른 자리로 본다(사이 빈 곳도 가까운 쪽으로)
        var x = e.GetPosition(root).X;
        var usageVisible = usagePart.Visibility == Visibility.Visible;
        var onUsage = usageVisible && x < usagePart.ActualWidth + usagePart.Margin.Right / 2;
        Host?.Expand(onUsage ? usageTab : systemTab);
    }
}

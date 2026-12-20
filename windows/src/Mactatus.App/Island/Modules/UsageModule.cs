using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Threading;
using Mactatus.App.UI;
using Mactatus.Core.Usage;

namespace Mactatus.App.Island.Modules;

/// <summary>AI 사용량 탭(서비스별 카드를 가로로) + 한도 알림.</summary>
internal sealed class UsageModule : IslandModule
{
    private readonly UsageStore store;
    private readonly UsageIslandView view;
    private readonly DispatcherTimer clock = new(DispatcherPriority.Background) { Interval = TimeSpan.FromSeconds(30) };

    public UsageModule(UsageStore store)
    {
        this.store = store;
        view = new UsageIslandView(store);
        view.RefreshRequested += () => _ = store.RefreshAsync(force: true);
        clock.Tick += (_, _) => view.Update(DateTimeOffset.Now);
    }

    public override string Title => "AI 사용량";
    public override string Glyph => IslandStyle.GlyphUsage;
    public override FrameworkElement Expanded => view;

    /// <summary>조회 결과가 바뀜.</summary>
    public void Refresh()
    {
        if (Host?.SelectedTab == this) view.Update(DateTimeOffset.Now);
    }

    public override void TabShown()
    {
        view.Update(DateTimeOffset.Now);
        clock.Start();
        // 열 때 1분 넘게 지났으면 바로 새로 고친다(알림 영역 창과 같은 규칙)
        if (store.LastRefresh is not { } last || DateTimeOffset.Now - last > TimeSpan.FromMinutes(1)) _ = store.RefreshAsync();
    }

    public override void TabHidden() => clock.Stop();

    /// <summary>한도 알림을 아일랜드에 잠깐 보여준다.</summary>
    public void ShowAlert(string title, string body, bool warning)
    {
        var icon = IslandStyle.FlashGlyph(warning ? Theme.GlyphWarning : Theme.GlyphInfo, warning ? Theme.Caution : Theme.TextSecondary);
        Flash.Show(IslandStyle.FlashRow(icon, title, null, $"{title}. {body}"), TimeSpan.FromSeconds(6));
    }

    public override void Dispose()
    {
        clock.Stop();
        base.Dispose();
    }
}

/// <summary>펼친 아일랜드의 AI 사용량(알림 영역 창과 같은 내용을 가로 카드로).</summary>
internal sealed class UsageIslandView : StackPanel
{
    private readonly UsageStore store;
    private readonly TextBlock updated;
    private readonly UniformGrid cards = new() { Rows = 1 };
    private readonly TextBlock empty;

    public UsageIslandView(UsageStore store)
    {
        this.store = store;
        var heading = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        heading.Children.Add(Theme.Text("AI 사용량", Theme.Body, strong: true));
        updated = IslandStyle.Line("", Theme.Caption, Theme.TextSecondary);
        updated.Margin = new Thickness(8, 1, 0, 0);
        heading.Children.Add(updated);
        var refresh = IslandStyle.GlyphButton(Theme.GlyphRefresh, "지금 새로 고침", (_, _) => RefreshRequested?.Invoke(), size: 14, width: 32, height: 28);
        DockPanel.SetDock(refresh, Dock.Right);
        var header = new DockPanel { LastChildFill = true, Margin = new Thickness(0, 0, 0, 8) };
        header.Children.Add(refresh);
        header.Children.Add(heading);
        Children.Add(header);

        empty = Theme.Text("표시할 서비스가 없어요. 설정에서 서비스를 켜거나 각 CLI에 로그인해 주세요.", Theme.Body, Theme.TextSecondary);
        empty.Margin = new Thickness(0, 8, 0, 8);
        Children.Add(empty);
        cards.Margin = new Thickness(-4, 0, -4, 0);
        Children.Add(cards);
        Update(DateTimeOffset.Now);
    }

    public event Action? RefreshRequested;

    public void Update(DateTimeOffset now)
    {
        updated.Text = store.IsRefreshing ? "새로 고치는 중…" : store.LastRefresh is { } last
            ? (now - last).TotalMinutes < 1 ? "방금 업데이트" : $"{(int)(now - last).TotalMinutes}분 전 업데이트"
            : "불러오는 중…";
        var providers = store.VisibleProviders;
        empty.Visibility = providers.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        cards.Children.Clear();
        cards.Columns = Math.Max(providers.Count, 1);
        foreach (var id in providers)
        {
            var card = Card(id, store.State(id) ?? new ProviderState(), now);
            card.Margin = new Thickness(4, 0, 4, 0);
            cards.Children.Add(card);
        }
    }

    private static Border Card(ProviderId id, ProviderState state, DateTimeOffset now)
    {
        var content = new StackPanel();
        var title = id == ProviderId.Gemini && state.Snapshot?.Source is { } source && source != id.DisplayName() ? $"{id.DisplayName()} · {source}" : id.DisplayName();
        var titleRow = new DockPanel { LastChildFill = true, Margin = new Thickness(0, 0, 0, 4) };
        if (state.Snapshot?.Plan is { Length: > 0 } plan)
        {
            var chip = new Border
            {
                Child = Theme.Text(plan, Theme.Caption - 1, Theme.TextSecondary, strong: true),
                Padding = new Thickness(6, 0, 6, 1),
                Margin = new Thickness(6, 0, 0, 0),
                CornerRadius = new CornerRadius(8),
                VerticalAlignment = VerticalAlignment.Center,
            };
            chip.SetResourceReference(Border.BackgroundProperty, Theme.Track);
            DockPanel.SetDock(chip, Dock.Right);
            titleRow.Children.Add(chip);
        }
        titleRow.Children.Add(IslandStyle.Line(title, Theme.Body, strong: true));
        content.Children.Add(titleRow);

        if (state.Snapshot is { } snapshot)
        {
            foreach (var window in snapshot.Windows) content.Children.Add(WindowRow(window, now));
            foreach (var note in snapshot.Notes)
            {
                var text = Theme.Text(note, Theme.Caption - 1, Theme.TextSecondary);
                text.Margin = new Thickness(0, 4, 0, 0);
                content.Children.Add(text);
            }
        }
        if (state.Issue is { } issue)
        {
            var row = new DockPanel { Margin = new Thickness(0, 6, 0, 0) };
            var minor = issue.Kind is IssueKind.NotConfigured or IssueKind.Unsupported;
            var glyph = Theme.Glyph(minor ? Theme.GlyphInfo : Theme.GlyphWarning, 12, minor ? Theme.TextSecondary : Theme.Caution);
            glyph.VerticalAlignment = VerticalAlignment.Top;
            glyph.Margin = new Thickness(0, 2, 6, 0);
            row.Children.Add(glyph);
            row.Children.Add(Theme.Text(issue.Message, Theme.Caption - 1, Theme.TextSecondary));
            content.Children.Add(row);
        }
        else if (state.Snapshot is null)
        {
            content.Children.Add(Theme.Text(state.IsLoading ? "새로 고치는 중…" : "불러오는 중…", Theme.Caption, Theme.TextSecondary));
        }

        var card = Theme.Card(content, 10);
        if (state.Issue is not null && state.Snapshot is not null) card.Opacity = 0.75;
        AutomationProperties.SetName(card, title);
        return card;
    }

    private static StackPanel WindowRow(UsageWindow window, DateTimeOffset now)
    {
        var panel = new StackPanel { Margin = new Thickness(0, 4, 0, 2) };
        var row = new DockPanel { LastChildFill = true };
        var percent = Theme.Number($"{(int)Math.Round(window.UsedPercent, MidpointRounding.AwayFromZero)}%", Theme.Caption + 1, strong: true);
        percent.Margin = new Thickness(6, 0, 0, 0);
        DockPanel.SetDock(percent, Dock.Right);
        row.Children.Add(percent);
        row.Children.Add(IslandStyle.Line(window.Title, Theme.Caption + 1));
        panel.Children.Add(row);
        var bar = new FractionBar { Height = 4, Margin = new Thickness(0, 3, 0, 2) };
        bar.Show(window.UsedPercent / 100, Theme.Status(window.UsedPercent / 100));
        panel.Children.Add(bar);
        if (UsageFormat.ResetText(window.ResetsAt, now) is { } reset) panel.Children.Add(IslandStyle.Line(reset, Theme.Caption - 1, Theme.TextTertiary));
        return panel;
    }
}

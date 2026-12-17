using System.Windows;
using System.Windows.Controls;
using Mactatus.Core.Usage;

namespace Mactatus.App.UI;

/// <summary>AI 사용량 창의 내용(macOS 버전의 사용량 팝오버와 같은 구성).</summary>
internal sealed class UsageFlyoutView : Border
{
    private readonly UsageStore store;
    private readonly TextBlock updated;
    private readonly StackPanel cards = new();

    public UsageFlyoutView(UsageStore store)
    {
        this.store = store;
        Padding = new Thickness(16, 14, 16, 12);

        var heading = new StackPanel();
        heading.Children.Add(Theme.Text("AI 사용량", Theme.Body, strong: true));
        updated = Theme.Text("", Theme.Caption, Theme.TextSecondary);
        heading.Children.Add(updated);
        var refresh = Theme.IconButton(Theme.GlyphRefresh, "지금 새로 고침", (_, _) => RefreshRequested?.Invoke());
        refresh.VerticalAlignment = VerticalAlignment.Top;
        var header = new DockPanel { LastChildFill = true, Margin = new Thickness(0, 0, 0, 10) };
        DockPanel.SetDock(refresh, Dock.Right);
        header.Children.Add(refresh);
        header.Children.Add(heading);

        var settings = Theme.TextButton("설정…", (_, _) => SettingsRequested?.Invoke());
        var quit = Theme.TextButton("종료", (_, _) => QuitRequested?.Invoke());
        var footer = new DockPanel { LastChildFill = false };
        DockPanel.SetDock(quit, Dock.Right);
        footer.Children.Add(settings);
        footer.Children.Add(quit);

        var root = new StackPanel();
        root.Children.Add(header);
        root.Children.Add(cards);
        root.Children.Add(Theme.DividerLine(8));
        root.Children.Add(footer);
        Child = root;
    }

    public event Action? RefreshRequested;
    public event Action? SettingsRequested;
    public event Action? QuitRequested;

    /// <summary>스토어 상태로 다시 그린다(조회 결과가 오거나 30초마다).</summary>
    public void Update(DateTimeOffset now)
    {
        updated.Text = store.IsRefreshing ? "새로 고치는 중…" : UpdatedText(now);
        cards.Children.Clear();
        var providers = store.VisibleProviders;
        if (providers.Count == 0)
        {
            var empty = Theme.Text("표시할 서비스가 없어요. 설정에서 서비스를 켜거나 각 CLI에 로그인해 주세요.", Theme.Body, Theme.TextSecondary);
            empty.Margin = new Thickness(0, 8, 0, 8);
            cards.Children.Add(empty);
            return;
        }
        foreach (var id in providers)
        {
            var card = ProviderCard(id, store.State(id) ?? new ProviderState(), now);
            card.Margin = new Thickness(0, 0, 0, 8);
            cards.Children.Add(card);
        }
    }

    private string UpdatedText(DateTimeOffset now)
    {
        if (store.LastRefresh is not { } last) return "불러오는 중…";
        var minutes = (int)((now - last).TotalMinutes);
        return minutes < 1 ? "방금 업데이트" : $"{minutes}분 전 업데이트";
    }

    private static Border ProviderCard(ProviderId id, ProviderState state, DateTimeOffset now)
    {
        var content = new StackPanel();

        // 제목 줄: 서비스 이름 · 요금제 · 불러오는 중
        var titleRow = new DockPanel { LastChildFill = false, Margin = new Thickness(0, 0, 0, 6) };
        var title = Theme.Text(Title(id, state.Snapshot), Theme.Body, strong: true);
        title.VerticalAlignment = VerticalAlignment.Center;
        titleRow.Children.Add(title);
        if (state.Snapshot?.Plan is { Length: > 0 } plan) titleRow.Children.Add(PlanChip(plan));
        if (state.IsLoading)
        {
            var loading = Theme.Text("새로 고치는 중…", Theme.Caption, Theme.TextTertiary);
            loading.VerticalAlignment = VerticalAlignment.Center;
            DockPanel.SetDock(loading, Dock.Right);
            titleRow.Children.Add(loading);
        }
        content.Children.Add(titleRow);

        if (state.Snapshot is { } snapshot)
        {
            foreach (var window in snapshot.Windows) content.Children.Add(WindowRow(window, now));
            foreach (var note in snapshot.Notes)
            {
                var text = Theme.Text(note, Theme.Caption, Theme.TextSecondary);
                text.Margin = new Thickness(0, 2, 0, 2);
                content.Children.Add(text);
            }
        }

        if (state.Issue is { } issue) content.Children.Add(IssueRow(issue, state.Snapshot?.FetchedAt, now));
        else if (state.Snapshot is null) content.Children.Add(Theme.Text("불러오는 중…", Theme.Caption, Theme.TextSecondary));

        var card = Theme.Card(content);
        // 실패해서 예전 값을 보여주는 중이면 흐리게
        if (state.Issue is not null && state.Snapshot is not null) card.Opacity = 0.75;
        return card;
    }

    /// <summary>Gemini는 실제로 읽은 곳(Antigravity)을 이름 옆에 붙인다.</summary>
    private static string Title(ProviderId id, UsageSnapshot? snapshot) =>
        id == ProviderId.Gemini && snapshot?.Source is { } source && source != id.DisplayName()
            ? $"{id.DisplayName()} · {source}"
            : id.DisplayName();

    private static Border PlanChip(string plan)
    {
        var chip = new Border
        {
            Child = Theme.Text(plan, Theme.Caption - 1, Theme.TextSecondary, strong: true),
            Padding = new Thickness(6, 0, 6, 1),
            Margin = new Thickness(8, 0, 0, 0),
            CornerRadius = new CornerRadius(8),
            VerticalAlignment = VerticalAlignment.Center,
        };
        chip.SetResourceReference(Border.BackgroundProperty, Theme.Track);
        return chip;
    }

    private static StackPanel WindowRow(UsageWindow window, DateTimeOffset now)
    {
        var row = new Grid { Margin = new Thickness(0, 4, 0, 4) };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var title = Theme.Text(window.Title);
        row.Children.Add(title);
        if (UsageFormat.ResetText(window.ResetsAt, now) is { } reset)
        {
            var resetText = Theme.Text(reset, Theme.Caption, Theme.TextSecondary);
            resetText.VerticalAlignment = VerticalAlignment.Center;
            resetText.Margin = new Thickness(8, 0, 8, 0);
            Grid.SetColumn(resetText, 1);
            row.Children.Add(resetText);
        }
        var percent = Theme.Number($"{(int)Math.Round(window.UsedPercent, MidpointRounding.AwayFromZero)}%", Theme.Body, strong: true);
        percent.MinWidth = 40;
        percent.TextAlignment = TextAlignment.Right;
        Grid.SetColumn(percent, 2);
        row.Children.Add(percent);

        var bar = new FractionBar { Margin = new Thickness(0, 0, 0, 2) };
        bar.Show(window.UsedPercent / 100, Theme.Status(window.UsedPercent / 100));

        var panel = new StackPanel();
        panel.Children.Add(row);
        panel.Children.Add(bar);
        return panel;
    }

    private static Grid IssueRow(UsageIssue issue, DateTimeOffset? staleSince, DateTimeOffset now)
    {
        var (glyph, brush) = issue.Kind switch
        {
            IssueKind.NeedsAction => (Theme.GlyphWarning, Theme.Caution),
            IssueKind.Network => (Theme.GlyphWifi, Theme.Caution),
            IssueKind.Failed => (Theme.GlyphError, Theme.Caution),
            _ => (Theme.GlyphInfo, Theme.TextSecondary),
        };
        var grid = new Grid { Margin = new Thickness(0, 6, 0, 0) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var icon = Theme.Glyph(glyph, 14, brush);
        icon.VerticalAlignment = VerticalAlignment.Top;
        icon.Margin = new Thickness(0, 1, 8, 0);
        grid.Children.Add(icon);

        var texts = new StackPanel();
        texts.Children.Add(Theme.Text(issue.Message, Theme.Caption));
        if (staleSince is { } since)
        {
            var minutes = Math.Max((int)((now - since).TotalMinutes), 1);
            texts.Children.Add(Theme.Text($"위 값은 {minutes}분 전 기준이에요", Theme.Caption - 1, Theme.TextSecondary));
        }
        Grid.SetColumn(texts, 1);
        grid.Children.Add(texts);
        return grid;
    }
}

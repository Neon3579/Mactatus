using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using Mactatus.App.Interop;
using Mactatus.App.UI;
using Mactatus.Core.Island;

namespace Mactatus.App.Island;

/// <summary>
/// 다이나믹 아일랜드의 동작(맥 버전 NotchController와 같은 규칙).
/// <list type="bullet">
/// <item>미니: 모듈 가운데 우선순위가 가장 높은 것(알림 &gt; 다운로드 &gt; 음악 &gt; AI 사용량·CPU)</item>
/// <item>마우스를 0.2초 올려 두거나 누르면 펼치고, 벗어나면 0.35초 뒤 접는다(파일을 끌고 들어오면 파일 트레이로 펼침)</item>
/// <item>펼칠 때 탭: 누른 미니의 탭 → 없으면 첫 탭. 접으면 선택을 잊는다</item>
/// </list>
/// </summary>
internal sealed class IslandController : IIslandHost, IDisposable
{
    private static readonly TimeSpan HoverDelay = TimeSpan.FromMilliseconds(200);
    private static readonly TimeSpan LeaveDelay = TimeSpan.FromMilliseconds(350);

    private readonly IslandSurface surface = new();
    private readonly IslandWindow window;
    private readonly List<IslandModule> modules = [];
    private readonly StackPanel tabs = new() { Orientation = Orientation.Horizontal };
    private readonly Border body = new() { Padding = new Thickness(16, 4, 16, 16) };
    private readonly ScrollViewer scroller;
    private readonly DispatcherTimer hoverTimer = new(DispatcherPriority.Input) { Interval = HoverDelay };
    private readonly DispatcherTimer leaveTimer = new(DispatcherPriority.Input) { Interval = LeaveDelay };
    private readonly Dictionary<IslandModule, RadioButton> tabButtons = [];
    private readonly List<IslandModule> tabOrder = [];
    private IslandModule? compactModule;
    private FrameworkElement? compactView;
    private IslandModule? selected;
    private bool expanded;
    private bool dragOut;
    private bool dropHover;
    private int menus;
    private nint previousForeground;
    private bool updateQueued;
    private bool disposed;

    public IslandController(Func<ContextMenu> menu)
    {
        window = new IslandWindow(surface);
        surface.SetResourceReference(IslandSurface.StrokeProperty, "DividerStrokeColorDefaultBrush");
        ApplyContrast();
        AutomationProperties.SetName(surface, "다이나믹 아일랜드");

        // 펼친 화면: 탭 줄 + 내용
        var settings = IslandStyle.GlyphButton(Theme.GlyphSettings, "설정", (_, _) =>
        {
            // 설정 창이 먼저 앞으로 나온 뒤 접는다(접으면서 키보드를 원래 앱에 돌려주지 않게)
            SettingsRequested?.Invoke();
            Collapse();
        });
        DockPanel.SetDock(settings, Dock.Right);
        var header = new DockPanel { LastChildFill = true, Margin = new Thickness(12, 8, 12, 4) };
        header.Children.Add(settings);
        header.Children.Add(tabs);
        AutomationProperties.SetName(tabs, "아일랜드 탭");

        scroller = new ScrollViewer
        {
            Content = body,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Focusable = false,
        };
        var layout = new Grid();
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        layout.Children.Add(header);
        Grid.SetRow(scroller, 1);
        layout.Children.Add(scroller);
        surface.ExpandedHost.Child = layout;

        surface.ContextMenu = menu();
        surface.ContextMenuOpening += (_, _) =>
        {
            // 메뉴 밖을 누르면 닫히게 먼저 앞으로 가져온다
            menus++;
            RememberForeground();
            Native.SetForegroundWindow(window.Handle);
        };
        surface.ContextMenuClosing += (_, _) =>
        {
            menus = Math.Max(0, menus - 1);
            // 메뉴 항목이 다른 창(설정 등)을 띄울 수 있어서 그 뒤에 키보드를 돌려준다
            surface.Dispatcher.BeginInvoke(() =>
            {
                ReturnForeground();
                ScheduleLeave();
            }, DispatcherPriority.Background);
        };

        surface.MouseEnter += (_, _) => OnMouseEnter();
        surface.MouseLeave += (_, _) => ScheduleLeave();
        surface.MouseLeftButtonUp += OnClick;
        surface.ContentSizeChanged += UpdateShape;
        surface.AllowDrop = true;
        surface.DragEnter += OnDragEnter;
        surface.DragOver += OnDragOver;
        surface.DragLeave += (_, _) =>
        {
            dropHover = false;
            ScheduleLeave();
        };
        surface.Drop += OnDrop;

        hoverTimer.Tick += (_, _) =>
        {
            hoverTimer.Stop();
            if (surface.IsMouseOver && !expanded) Expand(null);
        };
        leaveTimer.Tick += (_, _) =>
        {
            leaveTimer.Stop();
            if (!Pinned && !surface.IsMouseOver) Collapse();
        };

        window.PreviewKeyDown += (_, e) =>
        {
            if (e.Key != Key.Escape) return;
            Collapse();
            e.Handled = true;
        };
        window.Deactivated += (_, _) => ScheduleLeave();
        window.FullScreenChanged += full =>
        {
            if (full) Collapse(animate: false);
        };
        SystemParameters.StaticPropertyChanged += OnSystemParameterChanged;
    }

    /// <summary>탭 줄의 톱니바퀴를 누름.</summary>
    public event Action? SettingsRequested;

    public bool HoverExpand { get; set; } = true;

    public bool HideInFullScreen
    {
        get => window.HideInFullScreen;
        set
        {
            window.HideInFullScreen = value;
            window.EvaluateFullScreen();
        }
    }

    /// <summary>전체 화면 앱 때문에 숨어 있음(이때는 알림을 보여주지 않는다).</summary>
    public bool IsHidden => window.IsHiddenForFullScreen || !window.IsVisible;

    public bool IsExpanded => expanded;

    public IslandModule? SelectedTab => expanded ? selected : null;

    public IReadOnlyList<IslandModule> Modules => modules;

    /// <summary>접지 않고 붙잡아 둠: 메뉴가 열림 · 파일을 끌고 나가는 중 · 파일을 끌고 들어옴 · 창이 활성(검색창에 입력 중 등).</summary>
    private bool Pinned => menus > 0 || dragOut || dropHover || window.IsActive;

    public void Show() => window.ShowIsland();

    /// <summary>해상도·배율·작업 표시줄 위치가 바뀌면 다시 자리를 잡는다.</summary>
    public void Reposition() => window.Reposition();

    public void Hide()
    {
        Collapse(animate: false);
        window.HideIsland();
    }

    /// <summary>모듈 목록을 바꾼다(설정에서 켜고 끔). 빠진 모듈은 여기서 정리한다.</summary>
    public void SetModules(IReadOnlyList<IslandModule> next)
    {
        foreach (var module in modules.Except(next).ToList())
        {
            module.Changed -= OnModuleChanged;
            if (selected == module)
            {
                module.TabHidden();
                selected = null;
            }
            module.Host = null;
            module.Dispose();
        }
        foreach (var module in next.Except(modules))
        {
            module.Host = this;
            module.Changed += OnModuleChanged;
        }
        modules.Clear();
        modules.AddRange(next);
        if (expanded && (selected is null || !selected.HasTab))
        {
            if (FirstTab() is { } first) Select(first);
            else Collapse(animate: false);
        }
        Update();
    }

    /// <summary>키보드로 연다(알림 영역 메뉴): 펼치고 창을 활성화해서 Tab 키로 움직일 수 있게 한다.</summary>
    public void OpenWithKeyboard()
    {
        if (IsHidden) return;
        RememberForeground();
        Expand(null);
        window.Activate();
        if (selected is not null && tabButtons.TryGetValue(selected, out var tab)) tab.Focus();
    }

    // 펼치기·접기

    public void Expand(IslandModule? tab)
    {
        if (disposed || IsHidden) return;
        hoverTimer.Stop();
        var target = tab is { HasTab: true } ? tab : FirstTab();
        if (target is null) return;
        Select(target);
        if (expanded)
        {
            UpdateShape();
            return;
        }
        expanded = true;
        selected?.TabShown();
        surface.ExpandedHost.Visibility = Visibility.Visible;
        surface.ExpandedHost.Opacity = 0;
        scroller.ScrollToTop();
        UpdateShape();
        Fade(surface.CompactHost, 0, 80);
        Fade(surface.ExpandedHost, 1, 180, delay: 100);
    }

    public void Collapse() => Collapse(animate: true);

    private void Collapse(bool animate)
    {
        hoverTimer.Stop();
        leaveTimer.Stop();
        if (!expanded) return;
        expanded = false;
        ReturnForeground();
        selected?.TabHidden();
        selected = null;
        foreach (var button in tabButtons.Values) button.IsChecked = false;
        UpdateShape(animate);
        if (!animate)
        {
            surface.ExpandedHost.BeginAnimation(UIElement.OpacityProperty, null);
            surface.ExpandedHost.Visibility = Visibility.Collapsed;
            surface.CompactHost.BeginAnimation(UIElement.OpacityProperty, null);
            surface.CompactHost.Opacity = 1;
            return;
        }
        Fade(surface.ExpandedHost, 0, 80, completed: () =>
        {
            if (!expanded) surface.ExpandedHost.Visibility = Visibility.Collapsed;
        });
        Fade(surface.CompactHost, 1, 180, delay: 120);
    }

    private IslandModule? FirstTab() => modules.FirstOrDefault(module => module.HasTab);

    private void Select(IslandModule module)
    {
        if (selected != module)
        {
            if (expanded) selected?.TabHidden();
            selected = module;
            body.Child = module.Expanded;
            scroller.ScrollToTop();
            if (expanded) module.TabShown();
        }
        if (tabButtons.TryGetValue(module, out var button)) button.IsChecked = true;
    }

    // 미니

    private void OnModuleChanged()
    {
        if (updateQueued || disposed) return;
        updateQueued = true;
        surface.Dispatcher.BeginInvoke(() =>
        {
            updateQueued = false;
            Update();
        }, DispatcherPriority.Background);
    }

    /// <summary>탭 목록과 미니 내용을 지금 상태에 맞춘다.</summary>
    private void Update()
    {
        if (disposed) return;
        UpdateTabs();
        if (expanded && selected is { HasTab: false }) Select(FirstTab() ?? selected);

        var pick = IslandPriority.Pick(modules, module => module.Compact?.Priority);
        var view = pick?.Compact?.View;
        compactModule = pick;
        if (view != compactView)
        {
            var previous = compactView;
            compactView = view;
            if (previous is not null)
            {
                Fade(previous, 0, 80, completed: () =>
                {
                    if (previous != compactView) surface.CompactHost.Children.Remove(previous);
                });
            }
            if (view is not null)
            {
                surface.CompactHost.Children.Remove(view);
                view.HorizontalAlignment = HorizontalAlignment.Center;
                view.VerticalAlignment = VerticalAlignment.Center;
                view.Opacity = 0;
                surface.CompactHost.Children.Add(view);
                Fade(view, 1, 180, delay: previous is null ? 0 : 60);
            }
        }
        UpdateShape();
    }

    private void UpdateTabs()
    {
        var wanted = modules.Where(module => module.HasTab).ToList();
        if (wanted.SequenceEqual(tabOrder)) return;
        tabOrder.Clear();
        tabOrder.AddRange(wanted);
        tabs.Children.Clear();
        tabButtons.Clear();
        foreach (var module in wanted)
        {
            var tab = IslandStyle.Tab(module.Glyph, module.Title);
            tab.IsChecked = expanded && selected == module;
            tab.Checked += (_, _) =>
            {
                if (expanded && selected != module)
                {
                    Select(module);
                    UpdateShape();
                }
            };
            tabButtons[module] = tab;
            tabs.Children.Add(tab);
        }
    }

    /// <summary>지금 상태에 맞는 모양 크기로 움직인다.</summary>
    private void UpdateShape() => UpdateShape(animate: true);

    private void UpdateShape(bool animate)
    {
        if (disposed) return;
        var compactWidth = surface.CompactDesiredWidth();
        var expandedHeight = surface.ExpandedDesiredHeight();
        surface.SetTargets(compactWidth, expandedHeight);
        var width = expanded ? IslandLayout.ExpandedWidth : compactWidth;
        var height = expanded ? expandedHeight : IslandLayout.CompactHeight;
        AnimateShape(width, height, animate);
    }

    private double targetWidth = double.NaN;
    private double targetHeight = double.NaN;

    private void AnimateShape(double width, double height, bool animate)
    {
        if (Math.Abs(width - targetWidth) < 0.5 && Math.Abs(height - targetHeight) < 0.5) return;
        targetWidth = width;
        targetHeight = height;
        if (!animate || !surface.IsVisible)
        {
            surface.BeginAnimation(IslandSurface.ShapeWidthProperty, null);
            surface.BeginAnimation(IslandSurface.ShapeHeightProperty, null);
            surface.ShapeWidth = width;
            surface.ShapeHeight = height;
            return;
        }
        var reduced = !SystemParameters.ClientAreaAnimation;
        var duration = TimeSpan.FromMilliseconds(reduced ? 150 : 500);
        IEasingFunction ease = reduced ? new CubicEase { EasingMode = EasingMode.EaseInOut } : new SpringEase { Seconds = duration.TotalSeconds };
        surface.BeginAnimation(IslandSurface.ShapeWidthProperty, new DoubleAnimation(width, duration) { EasingFunction = ease });
        surface.BeginAnimation(IslandSurface.ShapeHeightProperty, new DoubleAnimation(height, duration) { EasingFunction = ease });
    }

    /// <summary>"애니메이션 효과"를 끄면 바로 바꾼다.</summary>
    private static void Fade(UIElement element, double to, double milliseconds, double delay = 0, Action? completed = null)
    {
        if (!SystemParameters.ClientAreaAnimation)
        {
            element.BeginAnimation(UIElement.OpacityProperty, null);
            element.Opacity = to;
            completed?.Invoke();
            return;
        }
        var animation = new DoubleAnimation(to, TimeSpan.FromMilliseconds(milliseconds)) { BeginTime = TimeSpan.FromMilliseconds(delay) };
        if (completed is not null) animation.Completed += (_, _) => completed();
        element.BeginAnimation(UIElement.OpacityProperty, animation);
    }

    // 마우스

    private void OnMouseEnter()
    {
        RememberForeground();
        leaveTimer.Stop();
        if (!expanded && HoverExpand && !IsHidden) hoverTimer.Start();
    }

    private void ScheduleLeave()
    {
        hoverTimer.Stop();
        if (!expanded) return;
        leaveTimer.Stop();
        leaveTimer.Start();
    }

    private void OnClick(object sender, MouseButtonEventArgs e)
    {
        if (expanded || e.Handled) return;
        e.Handled = true;
        if (compactModule is { } module) module.CompactClicked(e);
        else Expand(null);
    }

    // 키보드

    /// <summary>지금 키보드를 가진 앱(아일랜드는 평소 키보드를 뺏지 않는다).</summary>
    private void RememberForeground()
    {
        var foreground = Native.GetForegroundWindow();
        if (foreground != 0 && foreground != window.Handle) previousForeground = foreground;
    }

    /// <summary>검색 칸·메뉴 때문에 아일랜드가 키보드를 받았다면, 끝난 뒤 원래 앱에 돌려준다(바로 붙여넣을 수 있게).</summary>
    private void ReturnForeground()
    {
        if (previousForeground == 0 || Native.GetForegroundWindow() != window.Handle) return;
        Native.SetForegroundWindow(previousForeground);
    }

    // 파일 끌어 오기 → 파일 트레이

    private IslandModule? DropTarget => modules.FirstOrDefault(module => module.AcceptsFileDrops);

    private void OnDragEnter(object sender, DragEventArgs e)
    {
        if (e.Data.GetDataPresent(DataFormats.FileDrop) && DropTarget is { } target && !dragOut)
        {
            dropHover = true;
            leaveTimer.Stop();
            Expand(target);
            e.Effects = DragDropEffects.Copy;
        }
        else
        {
            e.Effects = DragDropEffects.None;
        }
        e.Handled = true;
    }

    private void OnDragOver(object sender, DragEventArgs e)
    {
        var accepts = e.Data.GetDataPresent(DataFormats.FileDrop) && DropTarget is not null && !dragOut;
        if (accepts) dropHover = true;
        e.Effects = accepts ? DragDropEffects.Copy : DragDropEffects.None;
        e.Handled = true;
    }

    private void OnDrop(object sender, DragEventArgs e)
    {
        dropHover = false;
        e.Handled = true;
        if (dragOut || DropTarget is not { } target || e.Data.GetData(DataFormats.FileDrop) is not string[] { Length: > 0 } paths) return;
        if (!expanded || selected != target) Expand(target);
        target.DropFiles(paths);
    }

    public void DragOutStarted()
    {
        dragOut = true;
        leaveTimer.Stop();
    }

    public void DragOutEnded()
    {
        dragOut = false;
        ScheduleLeave();
    }

    // 고대비

    private void OnSystemParameterChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(SystemParameters.HighContrast)) ApplyContrast();
    }

    /// <summary>고대비에서는 검정 대신 시스템 창 색과 테두리 색을 쓴다.</summary>
    private void ApplyContrast()
    {
        if (SystemParameters.HighContrast)
        {
            window.ThemeMode = ThemeMode.System;
            surface.SetResourceReference(IslandSurface.FillProperty, SystemColors.WindowBrushKey);
            surface.SetResourceReference(IslandSurface.StrokeProperty, SystemColors.WindowTextBrushKey);
        }
        else
        {
            window.ThemeMode = ThemeMode.Dark;
            surface.Fill = System.Windows.Media.Brushes.Black;
            surface.SetResourceReference(IslandSurface.StrokeProperty, "DividerStrokeColorDefaultBrush");
        }
    }

    public void Dispose()
    {
        if (disposed) return;
        disposed = true;
        SystemParameters.StaticPropertyChanged -= OnSystemParameterChanged;
        hoverTimer.Stop();
        leaveTimer.Stop();
        foreach (var module in modules)
        {
            module.Changed -= OnModuleChanged;
            module.Dispose();
        }
        modules.Clear();
        window.AllowClose = true;
        window.Close();
    }
}

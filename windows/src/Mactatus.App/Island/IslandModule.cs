using System.Windows;
using System.Windows.Input;
using System.Windows.Threading;
using Mactatus.Core.Island;

namespace Mactatus.App.Island;

/// <summary>모듈이 아일랜드에 부탁할 수 있는 일.</summary>
internal interface IIslandHost
{
    /// <summary>펼친다(<paramref name="tab"/>이 null이면 첫 탭).</summary>
    void Expand(IslandModule? tab);

    void Collapse();

    bool IsExpanded { get; }

    /// <summary>펼친 상태에서 지금 보이는 탭.</summary>
    IslandModule? SelectedTab { get; }

    /// <summary>파일을 끌어 나가는 중(끝날 때까지 접지 않는다).</summary>
    void DragOutStarted();

    void DragOutEnded();
}

/// <summary>
/// 아일랜드의 기능 하나(맥 버전 NotchModule과 같은 역할). 미니로 보여줄 내용·우선순위와 펼친 탭의 내용을 낸다.
/// 화면 요소는 한 번 만들어 두고 값만 바꾼다. 모든 멤버는 화면(UI) 스레드에서만 쓴다.
/// </summary>
internal abstract class IslandModule : IDisposable
{
    protected IslandModule() => Flash = new IslandFlash(NotifyChanged);

    /// <summary>탭 이름(화면 읽기 프로그램과 도구 설명).</summary>
    public abstract string Title { get; }

    /// <summary>탭 아이콘(Segoe Fluent Icons 글자).</summary>
    public abstract string Glyph { get; }

    /// <summary>펼친 화면에 탭이 있는지.</summary>
    public virtual bool HasTab => Expanded is not null;

    /// <summary>파일을 끌어다 놓을 수 있는지(파일 트레이).</summary>
    public virtual bool AcceptsFileDrops => false;

    /// <summary>잠깐 보여주는 알림(충전 시작·다운로드 완료 등). 보이는 동안 가장 높은 우선순위로 미니에 나온다.</summary>
    public IslandFlash Flash { get; }

    public IIslandHost? Host { get; set; }

    /// <summary>지금 미니로 보여줄 내용(없으면 null).</summary>
    public (FrameworkElement View, int Priority)? Compact =>
        Flash.View is { } flash ? (flash, IslandPriority.Alert) : CompactContent;

    /// <summary>알림이 아닐 때 미니로 보여줄 내용.</summary>
    protected virtual (FrameworkElement View, int Priority)? CompactContent => null;

    /// <summary>탭을 열면 보여줄 내용(없으면 탭이 없다).</summary>
    public virtual FrameworkElement? Expanded => null;

    /// <summary>미니·탭 내용이 바뀜(아일랜드가 크기와 우선순위를 다시 본다).</summary>
    public event Action? Changed;

    protected void NotifyChanged() => Changed?.Invoke();

    /// <summary>탭이 보이기 시작함·그만 보임(그동안만 자주 갱신한다).</summary>
    public virtual void TabShown()
    {
    }

    public virtual void TabHidden()
    {
    }

    /// <summary>미니를 누름. 기본은 이 모듈의 탭(없으면 첫 탭)을 펼친다.</summary>
    public virtual void CompactClicked(MouseButtonEventArgs e) => Host?.Expand(HasTab ? this : null);

    /// <summary>파일을 놓음.</summary>
    public virtual void DropFiles(IReadOnlyList<string> paths)
    {
    }

    public virtual void Dispose() => Flash.Clear();
}

/// <summary>모듈의 잠깐 알림. 정한 시간이 지나면 저절로 사라진다(맥 버전 NotchFlash와 같음).</summary>
internal sealed class IslandFlash(Action changed)
{
    private readonly DispatcherTimer timer = new(DispatcherPriority.Background);

    public FrameworkElement? View { get; private set; }

    /// <summary>보여준다. 이미 보이는 중이면 내용과 시간을 바꾼다.</summary>
    public void Show(FrameworkElement view, TimeSpan duration)
    {
        timer.Stop();
        timer.Interval = duration;
        timer.Tick -= OnTick;
        timer.Tick += OnTick;
        View = view;
        timer.Start();
        changed();
    }

    public void Clear()
    {
        timer.Stop();
        if (View is null) return;
        View = null;
        changed();
    }

    private void OnTick(object? sender, EventArgs e) => Clear();
}

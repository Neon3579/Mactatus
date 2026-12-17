namespace Mactatus.Core.Usage;

public enum ProviderId
{
    Claude,
    Codex,
    Gemini,
}

public static class ProviderIds
{
    public static readonly IReadOnlyList<ProviderId> All = [ProviderId.Claude, ProviderId.Codex, ProviderId.Gemini];

    public static string DisplayName(this ProviderId id) => id switch
    {
        ProviderId.Claude => "Claude Code",
        ProviderId.Codex => "Codex",
        ProviderId.Gemini => "Gemini",
        _ => id.ToString(),
    };

    /// <summary>설정·알림 키에 쓰는 이름("claude", "codex", "gemini").</summary>
    public static string Key(this ProviderId id) => id.ToString().ToLowerInvariant();
}

/// <summary>한도 창 하나(예: 5시간 세션, 주간).</summary>
public sealed record UsageWindow
{
    public UsageWindow(string id, string title, double usedPercent, DateTimeOffset? resetsAt)
    {
        Id = id;
        Title = title;
        UsedPercent = double.IsNaN(usedPercent) ? 0 : Math.Clamp(usedPercent, 0, 100);
        ResetsAt = resetsAt;
    }

    public string Id { get; }
    public string Title { get; }

    /// <summary>사용한 비율(0~100).</summary>
    public double UsedPercent { get; }

    public DateTimeOffset? ResetsAt { get; }
}

/// <summary>한 서비스의 사용량 조회 결과. Source는 실제로 읽은 곳(예: "Antigravity").</summary>
public sealed record UsageSnapshot(
    ProviderId Provider,
    string Source,
    string? Plan,
    IReadOnlyList<UsageWindow> Windows,
    IReadOnlyList<string> Notes,
    DateTimeOffset FetchedAt)
{
    /// <summary>가장 많이 쓴 한도 창(같으면 앞의 것).</summary>
    public UsageWindow? MostConstrained => Windows.Count == 0 ? null : Windows.MaxBy(w => w.UsedPercent);

    public UsageSnapshot AddingNotes(IEnumerable<string> notes) => this with { Notes = [.. Notes, .. notes] };
}

public enum IssueKind
{
    /// <summary>설치·로그인이 안 됨 — 사용자가 이 서비스를 안 쓸 가능성이 큼</summary>
    NotConfigured,

    /// <summary>사용자가 무언가 하면 해결됨(예: 앱 켜기)</summary>
    NeedsAction,

    /// <summary>지원이 끝난 경로</summary>
    Unsupported,

    /// <summary>네트워크 연결·시간 초과(다음 조회 때 저절로 풀릴 가능성이 큼)</summary>
    Network,

    /// <summary>그 밖의 실패(응답 형식이 바뀜 등)</summary>
    Failed,
}

/// <summary>조회가 안 될 때 화면에 보여줄 이유. 메시지에 토큰 같은 비밀 값을 넣지 않는다.</summary>
public sealed class UsageIssue(IssueKind kind, string message) : Exception(message)
{
    public IssueKind Kind { get; } = kind;

    public static UsageIssue Failed(string message) => new(IssueKind.Failed, message);
    public static UsageIssue Network(string message) => new(IssueKind.Network, message);
    public static UsageIssue NeedsAction(string message) => new(IssueKind.NeedsAction, message);
    public static UsageIssue NotConfigured(string message) => new(IssueKind.NotConfigured, message);
    public static UsageIssue Unsupported(string message) => new(IssueKind.Unsupported, message);
}

/// <summary>화면이 쓰는 서비스별 상태.</summary>
public sealed class ProviderState
{
    /// <summary>마지막으로 성공한 결과(실패해도 남겨 둔다).</summary>
    public UsageSnapshot? Snapshot { get; set; }

    public UsageIssue? Issue { get; set; }
    public bool IsLoading { get; set; }
    public DateTimeOffset? LastAttempt { get; set; }
}

public interface IUsageProvider
{
    ProviderId Id { get; }

    /// <summary>실패하면 <see cref="UsageIssue"/>를 던진다.</summary>
    Task<UsageSnapshot> FetchAsync(CancellationToken cancellation);
}

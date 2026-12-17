using System.Text.Json;
using System.Text.Json.Serialization;
using Mactatus.Core.Usage;

namespace Mactatus.Core.Settings;

/// <summary>사용량 알림 영역 아이콘 모양.</summary>
public enum UsageIconStyle
{
    /// <summary>원형 게이지(가장 빠듯한 한도만큼 채움)</summary>
    Gauge,

    /// <summary>퍼센트 숫자</summary>
    Number,
}

/// <summary>시스템 리소스 알림 영역 아이콘 모양.</summary>
public enum SystemIconStyle
{
    /// <summary>CPU 그래프</summary>
    Graph,

    /// <summary>CPU 퍼센트 숫자</summary>
    Number,

    /// <summary>칩 모양 아이콘만</summary>
    Icon,
}

/// <summary>
/// 앱 설정. 바꾸면 바로 <c>%APPDATA%\Mactatus\settings.json</c>에 저장한다.
/// UI 스레드에서만 읽고 쓴다.
/// </summary>
public sealed class AppSettings
{
    private static readonly JsonSerializerOptions Options = new()
    {
        WriteIndented = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.CamelCase) },
    };

    private readonly string? path;
    private Data data;

    private AppSettings(string? path, Data data)
    {
        this.path = path;
        this.data = data;
    }

    /// <summary>설정이 바뀌면(바뀐 항목 이름).</summary>
    public event Action<string>? Changed;

    /// <summary>기본 위치(%APPDATA%\Mactatus\settings.json)의 설정.</summary>
    public static AppSettings Load() => Load(Path.Combine(UserPaths.MactatusData, "settings.json"));

    /// <summary>파일이 없거나 깨졌으면 기본값으로 시작한다(바꾸면 그 파일에 새로 쓴다).</summary>
    public static AppSettings Load(string path)
    {
        Data? data = null;
        if (SharedFile.ReadAllBytes(path) is { } bytes)
        {
            try
            {
                data = JsonSerializer.Deserialize<Data>(bytes, Options);
            }
            catch (JsonException)
            {
                Log.Error("settings", "설정 파일을 읽지 못해 기본값을 써요.");
            }
        }
        return new AppSettings(path, (data ?? new Data()).Normalized());
    }

    /// <summary>저장하지 않는 설정(스냅숏 모드용).</summary>
    public static AppSettings InMemory() => new(null, new Data());

    /// <summary>사용량 조회 주기(분).</summary>
    public int RefreshMinutes { get => data.RefreshMinutes; set => Set(data with { RefreshMinutes = value }); }

    public bool AlertsEnabled { get => data.AlertsEnabled; set => Set(data with { AlertsEnabled = value }); }
    public int WarnPercent { get => data.WarnPercent; set => Set(data with { WarnPercent = value }); }
    public int CriticalPercent { get => data.CriticalPercent; set => Set(data with { CriticalPercent = value }); }
    public bool ResetAlertsEnabled { get => data.ResetAlertsEnabled; set => Set(data with { ResetAlertsEnabled = value }); }
    public bool ClaudeEnabled { get => data.ClaudeEnabled; set => Set(data with { ClaudeEnabled = value }); }
    public bool CodexEnabled { get => data.CodexEnabled; set => Set(data with { CodexEnabled = value }); }
    public bool GeminiEnabled { get => data.GeminiEnabled; set => Set(data with { GeminiEnabled = value }); }

    /// <summary>Claude 토큰이 만료됐을 때 <c>claude -p /usage</c>로 다시 읽어도 되는지.</summary>
    public bool ClaudeCliRefresh { get => data.ClaudeCliRefresh; set => Set(data with { ClaudeCliRefresh = value }); }

    public UsageIconStyle UsageIconStyle { get => data.UsageIconStyle; set => Set(data with { UsageIconStyle = value }); }

    /// <summary>시스템 리소스 아이콘을 알림 영역에 보일지.</summary>
    public bool SystemIconEnabled { get => data.SystemIconEnabled; set => Set(data with { SystemIconEnabled = value }); }

    public SystemIconStyle SystemIconStyle { get => data.SystemIconStyle; set => Set(data with { SystemIconStyle = value }); }

    /// <summary>창에 보여줄 CPU 상위 프로그램 수(0이면 숨김).</summary>
    public int ProcessCount { get => data.ProcessCount; set => Set(data with { ProcessCount = value }); }

    public bool IsEnabled(ProviderId id) => id switch
    {
        ProviderId.Claude => ClaudeEnabled,
        ProviderId.Codex => CodexEnabled,
        ProviderId.Gemini => GeminiEnabled,
        _ => false,
    };

    public AlertSettings Alerts => new(AlertsEnabled, WarnPercent, CriticalPercent, ResetAlertsEnabled);

    private void Set(Data next, [System.Runtime.CompilerServices.CallerMemberName] string name = "")
    {
        next = next.Normalized();
        if (next == data) return;
        data = next;
        Save();
        Changed?.Invoke(name);
    }

    private void Save()
    {
        if (path is null) return;
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            // 쓰는 도중에 꺼져도 설정 파일이 깨지지 않게 임시 파일에 쓴 뒤 바꿔 넣는다
            var temporary = path + ".tmp";
            File.WriteAllBytes(temporary, JsonSerializer.SerializeToUtf8Bytes(data, Options));
            File.Move(temporary, path, overwrite: true);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Log.Error("settings", $"설정을 저장하지 못했어요: {error.GetType().Name}");
        }
    }

    /// <summary>저장되는 값(macOS 버전과 같은 기본값).</summary>
    private sealed record Data
    {
        public int RefreshMinutes { get; init; } = 3;
        public bool AlertsEnabled { get; init; } = true;
        public int WarnPercent { get; init; } = 80;
        public int CriticalPercent { get; init; } = 95;
        public bool ResetAlertsEnabled { get; init; }
        public bool ClaudeEnabled { get; init; } = true;
        public bool CodexEnabled { get; init; } = true;
        public bool GeminiEnabled { get; init; } = true;
        public bool ClaudeCliRefresh { get; init; } = true;
        public UsageIconStyle UsageIconStyle { get; init; } = UsageIconStyle.Gauge;
        public bool SystemIconEnabled { get; init; } = true;
        public SystemIconStyle SystemIconStyle { get; init; } = SystemIconStyle.Graph;
        public int ProcessCount { get; init; } = 5;

        /// <summary>범위를 벗어난 값(손으로 고친 파일 등)을 바로잡는다.</summary>
        public Data Normalized() => this with
        {
            RefreshMinutes = Math.Clamp(RefreshMinutes, 1, 60),
            WarnPercent = Math.Clamp(WarnPercent, 50, 95),
            CriticalPercent = Math.Clamp(CriticalPercent, 60, 100),
            ProcessCount = Math.Clamp(ProcessCount, 0, 10),
            UsageIconStyle = Enum.IsDefined(UsageIconStyle) ? UsageIconStyle : UsageIconStyle.Gauge,
            SystemIconStyle = Enum.IsDefined(SystemIconStyle) ? SystemIconStyle : SystemIconStyle.Graph,
        };
    }
}

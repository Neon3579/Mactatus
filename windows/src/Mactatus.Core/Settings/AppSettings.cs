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

    /// <summary>AI 사용량 아이콘을 알림 영역에 보일지(한도 알림 풍선도 이 아이콘으로 보낸다).</summary>
    public bool UsageIconEnabled { get => data.UsageIconEnabled; set => Set(data with { UsageIconEnabled = value }); }

    // 다이나믹 아일랜드

    /// <summary>화면 위쪽 가운데의 다이나믹 아일랜드를 띄울지.</summary>
    public bool IslandEnabled { get => data.IslandEnabled; set => Set(data with { IslandEnabled = value }); }

    /// <summary>마우스를 올리면 펼칠지(끄면 눌러야 펼친다).</summary>
    public bool IslandHoverExpand { get => data.IslandHoverExpand; set => Set(data with { IslandHoverExpand = value }); }

    /// <summary>전체 화면 앱(게임·동영상·발표)이 앞에 있으면 숨길지.</summary>
    public bool IslandHideInFullScreen { get => data.IslandHideInFullScreen; set => Set(data with { IslandHideInFullScreen = value }); }

    public bool MediaEnabled { get => data.MediaEnabled; set => Set(data with { MediaEnabled = value }); }
    public bool DownloadsEnabled { get => data.DownloadsEnabled; set => Set(data with { DownloadsEnabled = value }); }
    public bool FileTrayEnabled { get => data.FileTrayEnabled; set => Set(data with { FileTrayEnabled = value }); }

    /// <summary>파일 트레이에 원본 대신 복사본을 담을지.</summary>
    public bool FileTrayKeepsCopies { get => data.FileTrayKeepsCopies; set => Set(data with { FileTrayKeepsCopies = value }); }

    /// <summary>담은 지 이 시간이 지나면 트레이에서 뺀다(0이면 안 뺌).</summary>
    public int FileTrayClearHours { get => data.FileTrayClearHours; set => Set(data with { FileTrayClearHours = value }); }

    public bool ScreenshotsEnabled { get => data.ScreenshotsEnabled; set => Set(data with { ScreenshotsEnabled = value }); }
    public bool ClipboardEnabled { get => data.ClipboardEnabled; set => Set(data with { ClipboardEnabled = value }); }

    /// <summary>고정하지 않은 클립보드 기록을 몇 개까지 남길지.</summary>
    public int ClipboardLimit { get => data.ClipboardLimit; set => Set(data with { ClipboardLimit = value }); }

    public bool BluetoothEnabled { get => data.BluetoothEnabled; set => Set(data with { BluetoothEnabled = value }); }

    /// <summary>상태 팝업: 충전·에너지 절약·Caps Lock.</summary>
    public bool StatusEnabled { get => data.StatusEnabled; set => Set(data with { StatusEnabled = value }); }

    /// <summary>상태 팝업에 볼륨 바뀜도 보일지(Windows 기본 볼륨 창도 함께 뜨므로 기본은 끔).</summary>
    public bool StatusVolume { get => data.StatusVolume; set => Set(data with { StatusVolume = value }); }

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
        public bool UsageIconEnabled { get; init; } = true;
        public bool IslandEnabled { get; init; } = true;
        public bool IslandHoverExpand { get; init; } = true;
        public bool IslandHideInFullScreen { get; init; } = true;
        public bool MediaEnabled { get; init; } = true;
        public bool DownloadsEnabled { get; init; } = true;
        public bool FileTrayEnabled { get; init; } = true;
        public bool FileTrayKeepsCopies { get; init; }
        public int FileTrayClearHours { get; init; } = 24;
        public bool ScreenshotsEnabled { get; init; } = true;
        public bool ClipboardEnabled { get; init; } = true;
        public int ClipboardLimit { get; init; } = 50;
        public bool BluetoothEnabled { get; init; } = true;
        public bool StatusEnabled { get; init; } = true;
        public bool StatusVolume { get; init; }

        /// <summary>범위를 벗어난 값(손으로 고친 파일 등)을 바로잡는다.</summary>
        public Data Normalized() => this with
        {
            RefreshMinutes = Math.Clamp(RefreshMinutes, 1, 60),
            WarnPercent = Math.Clamp(WarnPercent, 50, 95),
            CriticalPercent = Math.Clamp(CriticalPercent, 60, 100),
            ProcessCount = Math.Clamp(ProcessCount, 0, 10),
            FileTrayClearHours = Math.Clamp(FileTrayClearHours, 0, 24 * 7),
            ClipboardLimit = Math.Clamp(ClipboardLimit, 10, 200),
            UsageIconStyle = Enum.IsDefined(UsageIconStyle) ? UsageIconStyle : UsageIconStyle.Gauge,
            SystemIconStyle = Enum.IsDefined(SystemIconStyle) ? SystemIconStyle : SystemIconStyle.Graph,
        };
    }
}

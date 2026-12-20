namespace Mactatus.Core.Metrics;

public enum CoreKind
{
    Performance,
    Efficiency,
    Unknown,
}

/// <summary>논리 프로세서 하나. Usage는 0~1. Core는 속한 물리 코어 번호(코어 배치를 못 읽었으면 null).</summary>
public sealed record CoreReading(int Index, CoreKind Kind, double Usage, int? Core = null);

/// <summary>코어 막대 한 묶음(하이브리드 CPU면 효율 코어 · 성능 코어, 아니면 하나).</summary>
public sealed record CoreGroup(CoreKind Kind, IReadOnlyList<CoreReading> Cores)
{
    /// <summary>효율 코어 → 성능 코어 → 나누지 않은 코어 순서.</summary>
    public static IReadOnlyList<CoreGroup> From(IReadOnlyList<CoreReading> cores) =>
        new[] { CoreKind.Efficiency, CoreKind.Performance, CoreKind.Unknown }
            .Select(kind => new CoreGroup(kind, cores.Where(core => core.Kind == kind).ToList()))
            .Where(group => group.Cores.Count > 0)
            .ToList();

    /// <summary>물리 코어 수. 코어 배치를 모르면 null.</summary>
    public int? PhysicalCores =>
        Cores.All(core => core.Core is not null) ? Cores.Select(core => core.Core).Distinct().Count() : null;

    /// <summary>
    /// 막대 아래 이름표. 막대는 논리 프로세서마다 하나라 작업 관리자처럼 "코어 8개 · 논리 프로세서 16개"로 쓴다.
    /// <paramref name="compact"/>면(자리가 좁음) 논리 프로세서 수를 뺀다.
    /// </summary>
    public string Label(bool compact = false)
    {
        if (PhysicalCores is not { } physical) return $"논리 프로세서 {Cores.Count}개";
        var name = Kind switch
        {
            CoreKind.Efficiency => "효율 코어",
            CoreKind.Performance => "성능 코어",
            _ => "코어",
        };
        return compact || physical == Cores.Count ? $"{name} {physical}개" : $"{name} {physical}개 · 논리 프로세서 {Cores.Count}개";
    }
}

/// <summary>CPU 전체. Total·User·System은 0~1(작업 관리자처럼 100%를 넘지 않게 자른다).</summary>
public sealed record CpuReading(double Total, double User, double System, IReadOnlyList<CoreReading> Cores);

/// <summary>CPU를 많이 쓰는 프로그램(같은 실행 파일의 프로세스는 합친다). CpuPercent는 전체 CPU 기준 %(작업 관리자와 같음).</summary>
public sealed record ProcessReading(string Key, string Name, double CpuPercent, int ProcessCount, string? ExecutablePath);

/// <summary>메모리(바이트). Used = Total − Available(작업 관리자의 "사용 중").</summary>
public sealed record MemoryReading(ulong Total, ulong Available, ulong Committed, ulong CommitLimit, ulong Cached)
{
    public ulong Used => Total > Available ? Total - Available : 0;
    public double UsedFraction => Total > 0 ? (double)Used / Total : 0;
}

/// <summary>시스템 드라이브. 속도는 초당 바이트.</summary>
public sealed record DiskReading(string VolumeName, long Total, long Available, double ReadRate, double WriteRate)
{
    public double UsedFraction => Total > 0 ? 1 - (double)Available / Total : 0;
}

/// <summary>네트워크. 속도는 초당 바이트(보여줄 때 비트로 바꾼다).</summary>
public sealed record NetworkReading(double DownRate, double UpRate, string? InterfaceName, string? Address);

public sealed record BatteryReading(
    int Percent,
    bool IsCharging,
    bool OnAC,
    int? MinutesRemaining,
    int? CycleCount,
    double? Health,
    double? Watts,
    bool BatterySaver);

/// <summary>한 번 측정한 결과. 자세히 보기(창이 열림)가 아니면 CPU·메모리만 채운다.</summary>
public sealed record SystemSnapshot(DateTimeOffset Date, CpuReading? Cpu, MemoryReading? Memory)
{
    /// <summary>GPU 사용률 0~1(모든 엔진 가운데 가장 바쁜 것, 작업 관리자와 같은 방식).</summary>
    public double? Gpu { get; init; }

    public DiskReading? Disk { get; init; }
    public NetworkReading? Network { get; init; }
    public BatteryReading? Battery { get; init; }
    public IReadOnlyList<ProcessReading> Processes { get; init; } = [];
}

/// <summary>최근 값들(그래프용, 최대 60개).</summary>
public sealed class MetricsHistory
{
    public const int Capacity = 60;

    private readonly List<double> cpu = [];
    private readonly List<double> memory = [];
    private readonly List<double> gpu = [];
    private readonly List<double> networkDown = [];
    private readonly List<double> networkUp = [];

    public IReadOnlyList<double> Cpu => cpu;
    public IReadOnlyList<double> Memory => memory;
    public IReadOnlyList<double> Gpu => gpu;
    public IReadOnlyList<double> NetworkDown => networkDown;
    public IReadOnlyList<double> NetworkUp => networkUp;

    public void Append(SystemSnapshot snapshot)
    {
        Push(cpu, snapshot.Cpu?.Total);
        Push(memory, snapshot.Memory?.UsedFraction);
        Push(gpu, snapshot.Gpu);
        Push(networkDown, snapshot.Network?.DownRate);
        Push(networkUp, snapshot.Network?.UpRate);
    }

    private static void Push(List<double> values, double? value)
    {
        if (value is not { } number) return;
        values.Add(number);
        if (values.Count > Capacity) values.RemoveRange(0, values.Count - Capacity);
    }
}

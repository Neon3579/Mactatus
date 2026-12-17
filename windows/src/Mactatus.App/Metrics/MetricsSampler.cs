using System.Diagnostics;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using Mactatus.App.Interop;
using Mactatus.Core.Metrics;

namespace Mactatus.App.Metrics;

/// <summary>
/// 시스템 리소스를 한 번 잰다. 한 스레드에서만 부른다(MetricsStore의 측정 스레드, 스냅숏 모드).
/// 자세히 보기(창이 열림)가 아니면 CPU·메모리만 잰다.
/// </summary>
internal sealed unsafe class MetricsSampler : IDisposable
{
    private const string CpuUtility = @"\Processor Information(*)\% Processor Utility";
    private const string CpuPrivileged = @"\Processor Information(*)\% Privileged Utility";
    private const string DiskRead = @"\PhysicalDisk(_Total)\Disk Read Bytes/sec";
    private const string DiskWrite = @"\PhysicalDisk(_Total)\Disk Write Bytes/sec";
    private const string GpuUtilization = @"\GPU Engine(*)\Utilization Percentage";

    private const int StatusInfoLengthMismatch = unchecked((int)0xC0000004);
    private static readonly TimeSpan BatteryDetailInterval = TimeSpan.FromSeconds(10);
    private static readonly TimeSpan VolumeLabelInterval = TimeSpan.FromMinutes(1);

    private readonly Stopwatch clock = Stopwatch.StartNew();
    private readonly PdhQuery? cpu = PdhQuery.Open(CpuUtility, CpuPrivileged);
    private SystemTimes? lastTimes;
    private readonly Dictionary<(int Group, int Number), CoreKind> coreKinds = ReadCoreKinds();
    private readonly ProcessCpuTracker processTracker = new();
    private readonly ProcessNames processNames = new();
    private readonly NetworkMeter network = new();

    // GPU 엔진 카운터는 인스턴스가 많아(프로세스 × 엔진) 창이 열려 있을 때만 연다
    private PdhQuery? detail;
    private bool detailOpened;

    private byte* processBuffer;
    private int processBufferSize;

    private BatteryDetails.Reading? batteryDetail;
    private readonly LastRun batteryDetailRead = new();
    private string? volumeLabel;
    private readonly LastRun volumeLabelRead = new();

    /// <summary>
    /// 비율(CPU 시간 차이·초당 바이트)의 기준점만 잡는다. 오래 쉬었다가 자세히 재기 시작할 때 부르고,
    /// 잠깐 뒤에 <see cref="Sample"/>을 부르면 그 사이의 값이 나온다.
    /// </summary>
    public void Prime(int processLimit)
    {
        SampleCpu();
        OpenDetail()?.Collect();
        network.Sample(clock.Elapsed, discard: true);
        if (processLimit > 0) SampleProcesses(processLimit);
    }

    public SystemSnapshot Sample(bool detailed, int processLimit)
    {
        var now = DateTimeOffset.Now;
        var cpuReading = SampleCpu();
        var memory = SampleMemory();
        if (!detailed) return new SystemSnapshot(now, cpuReading, memory);

        var detailQuery = OpenDetail();
        detailQuery?.Collect();
        return new SystemSnapshot(now, cpuReading, memory)
        {
            Gpu = detailQuery is not null && detailQuery.Has(GpuUtilization) && detailQuery.Read(GpuUtilization) is { } engines
                ? GpuMath.Utilization(engines)
                : null,
            Disk = SampleDisk(detailQuery),
            Network = network.Sample(clock.Elapsed, discard: false),
            Battery = SampleBattery(),
            Processes = processLimit > 0 ? SampleProcesses(processLimit) : [],
        };
    }

    /// <summary>창이 닫혀 자세히 잴 일이 없으면 무거운 카운터를 닫는다.</summary>
    public void CloseDetail()
    {
        detail?.Dispose();
        detail = null;
        detailOpened = false;
    }

    // CPU

    private CpuReading? SampleCpu()
    {
        // 카운터를 못 읽는 PC에서 바로 바꿔 쓸 수 있게 누적 시간은 늘 받아 둔다(호출 한 번이라 가볍다)
        var previousTimes = lastTimes;
        lastTimes = Native.GetSystemTimes(out var idle, out var kernel, out var user) ? new SystemTimes(idle, kernel, user) : null;

        if (cpu is not null && cpu.Collect() && cpu.Read(CpuUtility) is { } utility
            && CpuMath.Reading(utility, cpu.Read(CpuPrivileged), coreKinds) is { } reading)
            return reading;
        return previousTimes is { } before && lastTimes is { } after ? CpuMath.Reading(before, after) : null;
    }

    private static Dictionary<(int Group, int Number), CoreKind> ReadCoreKinds()
    {
        var length = 0;
        Native.GetLogicalProcessorInformationEx(ProcessorTopology.RelationProcessorCore, null, ref length);
        if (length <= 0 || length > 1 << 20) return [];
        var buffer = new byte[length];
        fixed (byte* pointer = buffer)
        {
            if (!Native.GetLogicalProcessorInformationEx(ProcessorTopology.RelationProcessorCore, pointer, ref length)) return [];
        }
        return ProcessorTopology.Parse(buffer.AsSpan(0, length));
    }

    // 메모리

    private static MemoryReading? SampleMemory()
    {
        var status = new Native.MEMORYSTATUSEX { dwLength = sizeof(Native.MEMORYSTATUSEX) };
        if (!Native.GlobalMemoryStatusEx(ref status)) return null;
        var performance = new Native.PERFORMANCE_INFORMATION { cb = sizeof(Native.PERFORMANCE_INFORMATION) };
        ulong committed = 0, limit = 0, cached = 0;
        if (Native.GetPerformanceInfo(ref performance, performance.cb))
        {
            var page = (ulong)performance.PageSize;
            committed = performance.CommitTotal * page;
            limit = performance.CommitLimit * page;
            cached = performance.SystemCache * page;
        }
        return new MemoryReading(status.ullTotalPhys, status.ullAvailPhys, committed, limit, cached);
    }

    // 디스크

    private PdhQuery? OpenDetail()
    {
        if (!detailOpened)
        {
            detailOpened = true;
            detail = PdhQuery.Open(DiskRead, DiskWrite, GpuUtilization);
        }
        return detail;
    }

    private DiskReading? SampleDisk(PdhQuery? query)
    {
        try
        {
            var root = Path.GetPathRoot(Environment.SystemDirectory);
            if (string.IsNullOrEmpty(root)) return null;
            var drive = new DriveInfo(root);
            if (!drive.IsReady) return null;
            if (volumeLabel is null || volumeLabelRead.IsDue(clock.Elapsed, VolumeLabelInterval))
            {
                var letter = root.TrimEnd('\\');
                var label = drive.VolumeLabel;
                // 탐색기처럼 이름이 없으면 "로컬 디스크 (C:)"
                volumeLabel = string.IsNullOrWhiteSpace(label) ? $"로컬 디스크 ({letter})" : $"{label} ({letter})";
                volumeLabelRead.Mark(clock.Elapsed);
            }
            return new DiskReading(volumeLabel, drive.TotalSize, drive.AvailableFreeSpace,
                query?.ReadSingle(DiskRead) ?? 0, query?.ReadSingle(DiskWrite) ?? 0);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException)
        {
            return null;
        }
    }

    // 배터리

    private BatteryReading? SampleBattery()
    {
        if (BatteryDetails.Basic() is not { } basic) return null;
        if (batteryDetailRead.IsDue(clock.Elapsed, BatteryDetailInterval))
        {
            batteryDetailRead.Mark(clock.Elapsed);
            try
            {
                batteryDetail = BatteryDetails.Read();
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or ExternalException)
            {
                batteryDetail = null;
            }
        }
        return new BatteryReading(basic.Percent, basic.Charging, basic.OnAC, basic.Minutes,
            batteryDetail?.CycleCount, batteryDetail?.Health, batteryDetail?.Watts, basic.Saver);
    }

    // 프로세스

    private IReadOnlyList<ProcessReading> SampleProcesses(int limit)
    {
        if (ReadProcessTable() is not { } entries) return [];
        var processorCount = Environment.ProcessorCount;
        var usages = processTracker.Update(entries, clock.Elapsed.Ticks + 1, processorCount, limit);
        processNames.Forget(entries);
        return usages
            .Select(usage =>
            {
                var path = processNames.PathFor(usage.TopPid, usage.ImageName);
                return new ProcessReading(usage.ImageName.ToLowerInvariant(), processNames.DisplayName(path, usage.ImageName),
                    usage.CpuPercent, usage.ProcessCount, path);
            })
            .ToList();
    }

    /// <summary>NtQuerySystemInformation(SystemProcessInformation). 작업 관리자와 같은 출처다.</summary>
    private List<ProcessEntry>? ReadProcessTable()
    {
        for (var attempt = 0; attempt < 4; attempt++)
        {
            if (processBuffer == null) GrowProcessBuffer(512 * 1024);
            var status = Native.NtQuerySystemInformation(ProcessTable.SystemProcessInformation, processBuffer, processBufferSize, out var needed);
            if (status == StatusInfoLengthMismatch)
            {
                // 그사이 프로세스가 늘 수 있으니 넉넉하게 잡는다
                GrowProcessBuffer(Math.Max(needed, processBufferSize) + 64 * 1024);
                continue;
            }
            if (status < 0) return null;
            return ProcessTable.Parse(new ReadOnlySpan<byte>(processBuffer, Math.Min(needed, processBufferSize)), (ulong)processBuffer);
        }
        return null;
    }

    private void GrowProcessBuffer(int size)
    {
        if (processBuffer != null) NativeMemory.Free(processBuffer);
        processBufferSize = size;
        processBuffer = (byte*)NativeMemory.Alloc((nuint)size);
    }

    public void Dispose()
    {
        cpu?.Dispose();
        CloseDetail();
        if (processBuffer != null)
        {
            NativeMemory.Free(processBuffer);
            processBuffer = null;
        }
    }
}

/// <summary>프로세스 번호 → 실행 파일 경로, 경로 → 보여줄 이름(파일 설명). 잰 스레드에서만 쓴다.</summary>
internal sealed unsafe class ProcessNames
{
    private readonly Dictionary<int, (string Name, string? Path)> paths = [];
    private readonly Dictionary<string, string> descriptions = new(StringComparer.OrdinalIgnoreCase);

    public string? PathFor(int pid, string imageName)
    {
        if (paths.TryGetValue(pid, out var cached) && cached.Name == imageName) return cached.Path;
        var path = Query(pid);
        paths[pid] = (imageName, path);
        return path;
    }

    /// <summary>작업 관리자처럼 파일 설명을 쓰고, 없으면 실행 파일 이름에서 .exe를 뺀다.</summary>
    public string DisplayName(string? path, string imageName)
    {
        var fallback = imageName.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? imageName[..^4] : imageName;
        if (path is null) return fallback;
        if (descriptions.TryGetValue(path, out var known)) return known;
        string name;
        try
        {
            var description = FileVersionInfo.GetVersionInfo(path).FileDescription?.Trim();
            name = string.IsNullOrEmpty(description) ? fallback : description;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException)
        {
            name = fallback;
        }
        if (descriptions.Count > 512) descriptions.Clear();
        descriptions[path] = name;
        return name;
    }

    /// <summary>끝난 프로세스의 기록을 지운다.</summary>
    public void Forget(IReadOnlyList<ProcessEntry> alive)
    {
        if (paths.Count < 256) return;
        var live = alive.Select(entry => entry.Pid).ToHashSet();
        foreach (var pid in paths.Keys.Where(pid => !live.Contains(pid)).ToList()) paths.Remove(pid);
    }

    private static string? Query(int pid)
    {
        if (pid <= 4) return null; // System Idle Process · System
        using var process = Native.OpenProcess(Native.PROCESS_QUERY_LIMITED_INFORMATION, 0, (uint)pid);
        if (process.IsInvalid) return null;
        var buffer = stackalloc char[1024];
        var size = 1024;
        return Native.QueryFullProcessImageName(process, 0, buffer, ref size) ? new string(buffer, 0, size) : null;
    }
}

/// <summary>인터넷으로 나가는 인터페이스(라우팅 표 기준)의 초당 바이트.</summary>
internal sealed class NetworkMeter
{
    // 라우팅 표에서 공용 주소(1.1.1.1)로 가는 인터페이스를 찾는다. 실제로 연결하거나 보내지는 않는다
    private const uint ProbeAddress = 0x01010101;

    private string? lastId;
    private long lastReceived;
    private long lastSent;
    private TimeSpan lastAt;

    public NetworkReading? Sample(TimeSpan now, bool discard)
    {
        NetworkInterface? chosen;
        try
        {
            chosen = Choose();
        }
        catch (NetworkInformationException)
        {
            chosen = null;
        }
        if (chosen is null)
        {
            lastId = null;
            return null;
        }

        long received, sent;
        string? address;
        try
        {
            var statistics = chosen.GetIPStatistics();
            received = statistics.BytesReceived;
            sent = statistics.BytesSent;
            address = chosen.GetIPProperties().UnicastAddresses
                .Select(unicast => unicast.Address)
                .FirstOrDefault(ip => ip.AddressFamily == AddressFamily.InterNetwork)?.ToString();
        }
        catch (NetworkInformationException)
        {
            lastId = null;
            return null;
        }

        var sameInterface = lastId == chosen.Id;
        var seconds = (now - lastAt).TotalSeconds;
        double down = 0, up = 0;
        if (sameInterface && seconds > 0 && !discard)
        {
            down = Math.Max(0, received - lastReceived) / seconds;
            up = Math.Max(0, sent - lastSent) / seconds;
        }
        (lastId, lastReceived, lastSent, lastAt) = (chosen.Id, received, sent, now);
        return discard ? null : new NetworkReading(down, up, chosen.Name, address);
    }

    private static NetworkInterface? Choose()
    {
        var candidates = NetworkInterface.GetAllNetworkInterfaces()
            .Where(item => item.OperationalStatus == OperationalStatus.Up
                && item.NetworkInterfaceType is not (NetworkInterfaceType.Loopback or NetworkInterfaceType.Tunnel))
            .ToList();
        if (candidates.Count == 0) return null;

        if (Native.GetBestInterface(ProbeAddress, out var index) == 0)
        {
            var best = candidates.FirstOrDefault(item => IPv4Index(item) == (int)index);
            if (best is not null) return best;
        }
        return candidates.FirstOrDefault(HasIPv4Gateway) ?? candidates[0];
    }

    private static int? IPv4Index(NetworkInterface item)
    {
        try
        {
            return item.Supports(NetworkInterfaceComponent.IPv4) ? item.GetIPProperties().GetIPv4Properties()?.Index : null;
        }
        catch (NetworkInformationException)
        {
            return null;
        }
    }

    private static bool HasIPv4Gateway(NetworkInterface item) =>
        item.GetIPProperties().GatewayAddresses.Any(gateway =>
            gateway.Address.AddressFamily == AddressFamily.InterNetwork && !gateway.Address.Equals(IPAddress.Any));
}

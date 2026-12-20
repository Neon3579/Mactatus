using System.Buffers.Binary;
using System.Text;
using Mactatus.Core.Metrics;

namespace Mactatus.Core.Tests;

internal static class MetricsTests
{
    [Test]
    public static void Formats()
    {
        Check.Equal("16 GB", MetricsFormat.Memory(16UL << 30));
        Check.Equal("7.8 GB", MetricsFormat.Memory(8_400_000_000));
        Check.Equal("512 MB", MetricsFormat.Memory(512UL << 20));
        Check.Equal("476 GB", MetricsFormat.Storage(512_000_000_000), "탐색기처럼 1024 기준");
        Check.Equal("1.81 TB", MetricsFormat.Storage(2_000_000_000_000));
        Check.Equal("15.9 GB", MetricsFormat.Storage(17_100_000_000));
        Check.Equal("0.97 TB", MetricsFormat.Storage(1000L << 30), "1000 GB부터 TB");
        Check.Equal("1.2 MB/s", MetricsFormat.Rate(1.2 * 1024 * 1024));
        Check.Equal("340 KB/s", MetricsFormat.Rate(340 * 1024));
        Check.Equal("0 KB/s", MetricsFormat.Rate(-5));
        Check.Equal("8.4 Mbps", MetricsFormat.BitRate(1_050_000));
        Check.Equal("120 Kbps", MetricsFormat.BitRate(15_000));
        Check.Equal("1.0 Gbps", MetricsFormat.BitRate(125_000_000));
        Check.Equal("37%", MetricsFormat.Percent(0.365));
        Check.Equal("2시간 54분", MetricsFormat.Duration(174));
        Check.Equal("45분", MetricsFormat.Duration(45));
        Check.Equal("2시간", MetricsFormat.Duration(120));
    }

    [Test]
    public static void CpuFromProcessorUtility()
    {
        Check.Equal((0, 3), CpuMath.ParseInstance("0,3"));
        Check.Null(CpuMath.ParseInstance("_Total"));
        Check.Null(CpuMath.ParseInstance("0,_Total"));

        var utility = new Dictionary<string, double>
        {
            ["_Total"] = 40, ["0,_Total"] = 40, ["0,1"] = 120, ["0,0"] = 10, ["1,0"] = 30, ["0,2"] = 0,
        };
        var privileged = new Dictionary<string, double> { ["_Total"] = 15 };
        var topology = new Dictionary<(int Group, int Number), CoreTopology>
        {
            [(0, 0)] = new(CoreKind.Performance, 0), [(0, 1)] = new(CoreKind.Performance, 0), [(0, 2)] = new(CoreKind.Efficiency, 1),
        };
        var cpu = Check.NotNull(CpuMath.Reading(utility, privileged, topology));
        Check.Near(0.40, cpu.Total);
        Check.Near(0.15, cpu.System);
        Check.Near(0.25, cpu.User);
        // 그룹·번호 순으로 정렬하고, 100%를 넘는 값은 자른다
        Check.Sequence([0.1, 1.0, 0.0, 0.3], cpu.Cores.Select(c => c.Usage));
        Check.Sequence([CoreKind.Performance, CoreKind.Performance, CoreKind.Efficiency, CoreKind.Unknown], cpu.Cores.Select(c => c.Kind));
        Check.Sequence([0, 1, 2, 3], cpu.Cores.Select(c => c.Index));
        Check.Sequence([0, 0, 1, (int?)null], cpu.Cores.Select(c => c.Core), "배치를 모르는 논리 프로세서는 코어 번호 없음");

        // 합계가 없으면 코어 평균, 커널 값이 없으면 모두 사용자
        var fallback = Check.NotNull(CpuMath.Reading(new Dictionary<string, double> { ["0,0"] = 20, ["0,1"] = 60 }, null, new Dictionary<(int, int), CoreTopology>()));
        Check.Near(0.4, fallback.Total);
        Check.Near(0.4, fallback.User);
        Check.Null(CpuMath.Reading(new Dictionary<string, double>(), null, new Dictionary<(int, int), CoreTopology>()));
    }

    [Test]
    public static void CoreGroupLabelsCountPhysicalCores()
    {
        // 8코어 16스레드(SMT, 하이브리드 아님): 작업 관리자처럼 코어와 논리 프로세서를 따로 센다
        var smt = Enumerable.Range(0, 16).Select(i => new CoreReading(i, CoreKind.Unknown, 0, i / 2)).ToList();
        var single = Check.NotNull(CoreGroup.From(smt).SingleOrDefault(), "묶음 하나");
        Check.Equal(8, single.PhysicalCores);
        Check.Equal("코어 8개 · 논리 프로세서 16개", single.Label());
        Check.Equal("코어 8개", single.Label(compact: true));

        // 하이브리드: 효율 코어 → 성능 코어 순서. 효율 코어는 SMT가 없어 수가 같다
        var hybrid = Enumerable.Range(0, 4).Select(i => new CoreReading(i, CoreKind.Performance, 0, i / 2))
            .Concat(Enumerable.Range(4, 4).Select(i => new CoreReading(i, CoreKind.Efficiency, 0, i - 2)))
            .ToList();
        var groups = CoreGroup.From(hybrid);
        Check.Sequence([CoreKind.Efficiency, CoreKind.Performance], groups.Select(g => g.Kind));
        Check.Equal("효율 코어 4개", groups[0].Label());
        Check.Equal("성능 코어 2개 · 논리 프로세서 4개", groups[1].Label());
        Check.Equal("성능 코어 2개", groups[1].Label(compact: true));

        // 코어 배치를 못 읽었으면 논리 프로세서로만 센다("코어 16개"라고 하지 않는다)
        var unknown = Enumerable.Range(0, 16).Select(i => new CoreReading(i, CoreKind.Unknown, 0)).ToList();
        Check.Equal("논리 프로세서 16개", CoreGroup.From(unknown)[0].Label());
        Check.Equal(0, CoreGroup.From([]).Count);
    }

    [Test]
    public static void CadenceStartsSafelyAndBacksOff()
    {
        var cadence = new MetricsCadence();
        // 처음에는 언제든(켜진 직후 0초, 오래 켜져 있던 뒤) 기준점부터 잡는다. 넘침(OverflowException)이 없어야 한다
        Check.True(cadence.NeedsPrime(TimeSpan.Zero), "켜진 직후");
        Check.True(cadence.NeedsPrime(TimeSpan.FromDays(400)), "오래 켜져 있던 뒤");
        Check.True(cadence.ShouldCloseDetail(TimeSpan.FromDays(400)), "자세히 잰 적이 없으면 닫아도 됨");

        cadence.Sampled(detailed: false, TimeSpan.FromSeconds(10));
        Check.True(cadence.NeedsPrime(TimeSpan.FromSeconds(10)), "간단히 잰 것은 기준점이 아님");

        cadence.Sampled(detailed: true, TimeSpan.FromSeconds(20));
        Check.True(!cadence.NeedsPrime(TimeSpan.FromSeconds(21)), "1초 간격이면 이어서 잰다");
        Check.True(cadence.NeedsPrime(TimeSpan.FromSeconds(23.5)), "3초 넘게 쉬면 다시 기준점");
        Check.True(!cadence.ShouldCloseDetail(TimeSpan.FromSeconds(45)), "창을 닫고 30초 전에는 카운터를 둔다");
        Check.True(cadence.ShouldCloseDetail(TimeSpan.FromSeconds(51)), "30초가 지나면 닫는다");

        Check.Equal(TimeSpan.FromSeconds(1), MetricsCadence.Interval(detailed: true, saver: true), "창이 열려 있으면 절약 중에도 1초");
        Check.Equal(TimeSpan.FromSeconds(5), MetricsCadence.Interval(detailed: false, saver: false));
        Check.Equal(TimeSpan.FromSeconds(10), MetricsCadence.Interval(detailed: false, saver: true));

        var refresher = new Refresher(TimeSpan.FromSeconds(10));
        Check.True(refresher.IsDue(TimeSpan.FromDays(400)), "처음에는 바로 읽는다");
        Check.True(!refresher.IsDue(TimeSpan.FromDays(400) + TimeSpan.FromSeconds(5)));
        Check.True(refresher.IsDue(TimeSpan.FromDays(400) + TimeSpan.FromSeconds(10)));
    }

    [Test]
    public static void CpuFromSystemTimesWhenCountersAreMissing()
    {
        // 4코어 × 1초(100ns 단위로 4천만) 동안: 유휴 +3천만, 커널 +3.5천만(유휴 포함), 사용자 +0.5천만
        var before = new SystemTimes(Idle: 100_000_000, Kernel: 150_000_000, User: 80_000_000);
        var after = new SystemTimes(Idle: 130_000_000, Kernel: 185_000_000, User: 85_000_000);
        var cpu = Check.NotNull(CpuMath.Reading(before, after));
        // 바쁨 = 4천만 − 유휴 3천만 = 25%(시스템 = 커널 − 유휴 = 0.5천만, 사용자 0.5천만)
        Check.Near(0.25, cpu.Total);
        Check.Near(0.125, cpu.System);
        Check.Near(0.125, cpu.User);
        Check.Equal(0, cpu.Cores.Count, "코어별 값은 없음");

        Check.Null(CpuMath.Reading(after, after), "시간이 흐르지 않음");
        Check.Null(CpuMath.Reading(after, before), "값이 줄어듦(되감김)");
        Check.Null(CpuMath.Reading(before, before with { Idle = before.Idle + 10, Kernel = before.Kernel + 5 }), "유휴가 커널보다 큼");
    }

    [Test]
    public static void GpuUsesBusiestEngine()
    {
        var values = new Dictionary<string, double>
        {
            ["pid_100_luid_0x00000000_0x0000D1C2_phys_0_eng_0_engtype_3D"] = 20,
            ["pid_200_luid_0x00000000_0x0000D1C2_phys_0_eng_0_engtype_3D"] = 25, // 같은 엔진은 더한다
            ["pid_100_luid_0x00000000_0x0000D1C2_phys_0_eng_3_engtype_VideoDecode"] = 30,
            ["pid_300_luid_0x00000000_0x0000AAAA_phys_0_eng_0_engtype_3D"] = 10, // 다른 GPU
            ["이상한 이름"] = 99,
        };
        Check.Near(0.45, Check.NotNull(GpuMath.Utilization(values)));
        Check.Null(GpuMath.Utilization([]));
        Check.Near(1.0, Check.NotNull(GpuMath.Utilization([new("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 180)])));
    }

    /// <summary>SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX(RelationProcessorCore) 항목 하나.</summary>
    private static byte[] CoreEntry(byte efficiency, ushort group, ulong mask, int relationship = ProcessorTopology.RelationProcessorCore)
    {
        var entry = new byte[48];
        BinaryPrimitives.WriteInt32LittleEndian(entry, relationship);
        BinaryPrimitives.WriteInt32LittleEndian(entry.AsSpan(4), entry.Length);
        entry[9] = efficiency;
        BinaryPrimitives.WriteUInt16LittleEndian(entry.AsSpan(30), 1);
        BinaryPrimitives.WriteUInt64LittleEndian(entry.AsSpan(32), mask);
        BinaryPrimitives.WriteUInt16LittleEndian(entry.AsSpan(40), group);
        return entry;
    }

    [Test]
    public static void HybridCoresFromEfficiencyClass()
    {
        // 성능 코어 2개(SMT로 논리 4개) + 효율 코어 2개, 사이에 다른 종류의 항목
        var buffer = CoreEntry(1, 0, 0b0011)
            .Concat(CoreEntry(1, 0, 0b1100))
            .Concat(CoreEntry(0, 0, 0b10000, relationship: 2))
            .Concat(CoreEntry(0, 0, 0b10000))
            .Concat(CoreEntry(0, 0, 0b100000))
            .ToArray();
        var topology = ProcessorTopology.Parse(buffer);
        Check.Equal(6, topology.Count);
        Check.Equal(CoreKind.Performance, topology[(0, 0)].Kind);
        Check.Equal(CoreKind.Performance, topology[(0, 3)].Kind);
        Check.Equal(CoreKind.Efficiency, topology[(0, 4)].Kind);
        Check.Equal(CoreKind.Efficiency, topology[(0, 5)].Kind);
        // 물리 코어 번호는 코어 항목이 나온 차례(다른 종류의 항목은 세지 않음)
        Check.Sequence([0, 0, 1, 1, 2, 3], Enumerable.Range(0, 6).Select(bit => topology[(0, bit)].Core));

        // 모두 같은 등급이면 나누지 않는다
        var uniform = ProcessorTopology.Parse(CoreEntry(0, 0, 0b11).Concat(CoreEntry(0, 1, 0b1)).ToArray());
        Check.Equal(CoreKind.Unknown, uniform[(1, 0)].Kind);
        Check.Equal(1, uniform[(1, 0)].Core);
        Check.Equal(0, ProcessorTopology.Parse(new byte[10]).Count, "잘린 버퍼");
    }

    /// <summary>SYSTEM_PROCESS_INFORMATION 항목들을 이어 붙인 버퍼(이름은 각 항목 뒤에 둔다).</summary>
    private static byte[] ProcessBuffer(ulong baseAddress, params (int Pid, string Name, long User, long Kernel)[] processes)
    {
        var buffer = new List<byte>();
        for (var i = 0; i < processes.Length; i++)
        {
            var (pid, name, user, kernel) = processes[i];
            var nameBytes = Encoding.Unicode.GetBytes(name);
            var entry = new byte[0x100 + nameBytes.Length];
            var start = (ulong)buffer.Count;
            BinaryPrimitives.WriteUInt32LittleEndian(entry, i == processes.Length - 1 ? 0u : (uint)entry.Length);
            BinaryPrimitives.WriteInt64LittleEndian(entry.AsSpan(0x28), user);
            BinaryPrimitives.WriteInt64LittleEndian(entry.AsSpan(0x30), kernel);
            BinaryPrimitives.WriteUInt16LittleEndian(entry.AsSpan(0x38), (ushort)nameBytes.Length);
            BinaryPrimitives.WriteUInt16LittleEndian(entry.AsSpan(0x3A), (ushort)nameBytes.Length);
            BinaryPrimitives.WriteUInt64LittleEndian(entry.AsSpan(0x40), name.Length == 0 ? 0 : baseAddress + start + 0x100);
            BinaryPrimitives.WriteUInt64LittleEndian(entry.AsSpan(0x50), (ulong)pid);
            nameBytes.CopyTo(entry, 0x100);
            buffer.AddRange(entry);
        }
        return buffer.ToArray();
    }

    [Test]
    public static void ProcessTableAndGrouping()
    {
        const ulong Base = 0x7FF6_0000_0000;
        var first = ProcessTable.Parse(ProcessBuffer(Base,
            (0, "", 0, 900_000_000),
            (4, "System", 0, 1_000),
            (100, "chrome.exe", 10_000, 0),
            (101, "chrome.exe", 20_000, 0),
            (200, "Code.exe", 5_000, 5_000)), Base);
        Check.Sequence(["System", "chrome.exe", "chrome.exe", "Code.exe"], first.Select(p => p.Name), "유휴(pid 0) 제외");
        Check.Sequence([4, 100, 101, 200], first.Select(p => p.Pid));
        Check.Sequence([1_000L, 10_000L, 20_000L, 10_000L], first.Select(p => p.CpuTime), "사용자 + 커널 시간");

        var tracker = new ProcessCpuTracker();
        Check.Equal(0, tracker.Update(first, timestamp: 10_000_000, processorCount: 4, limit: 5).Count, "첫 측정은 비교 대상이 없음");

        // 1초(10,000,000 × 100ns) 동안: chrome 두 프로세스 합 0.6초, Code 0.2초, 새 프로세스는 비교하지 않음
        var second = ProcessTable.Parse(ProcessBuffer(Base,
            (4, "System", 0, 1_000),
            (100, "chrome.exe", 10_000 + 2_000_000, 0),
            (101, "chrome.exe", 20_000 + 4_000_000, 0),
            (200, "Code.exe", 5_000 + 1_000_000, 5_000 + 1_000_000),
            (300, "new.exe", 9_000_000, 0)), Base);
        var top = tracker.Update(second, timestamp: 20_000_000, processorCount: 4, limit: 5);
        Check.Sequence(["chrome.exe", "Code.exe"], top.Select(p => p.ImageName));
        Check.Near(15, top[0].CpuPercent, 1e-9, "chrome %"); // 0.6초 / (1초 × 4코어)
        Check.Equal(2, top[0].ProcessCount);
        Check.Equal(101, top[0].TopPid);
        Check.Near(5, top[1].CpuPercent, 1e-9, "Code %");
        Check.Equal(0, tracker.Update(second, timestamp: 30_000_000, processorCount: 4, limit: 5).Count, "변화 없으면 목록 없음");
    }

    [Test]
    public static void BrokenProcessBufferIsSafe()
    {
        Check.Equal(0, ProcessTable.Parse(new byte[0x20], 0).Count);
        var buffer = ProcessBuffer(0x1000, (7, "a.exe", 1, 1));
        // 이름 주소가 버퍼 밖이면 이름 없이 읽는다
        BinaryPrimitives.WriteUInt64LittleEndian(buffer.AsSpan(0x40), 0xFFFF_FFFF_0000);
        Check.Sequence([""], ProcessTable.Parse(buffer, 0x1000).Select(p => p.Name));
    }

    [Test]
    public static void HistoryKeepsLastSixty()
    {
        var history = new MetricsHistory();
        for (var i = 0; i < 70; i++)
        {
            history.Append(new SystemSnapshot(Fixtures.Now, new CpuReading(i / 100.0, 0, 0, []), null) { Gpu = i % 2 == 0 ? 0.5 : null });
        }
        Check.Equal(MetricsHistory.Capacity, history.Cpu.Count);
        Check.Near(0.10, history.Cpu[0]);
        Check.Near(0.69, history.Cpu[^1]);
        Check.Equal(35, history.Gpu.Count, "값이 없으면 넣지 않음");
        Check.Equal(0, history.Memory.Count);
    }

    [Test]
    public static void MemoryAndDiskFractions()
    {
        var memory = new MemoryReading(Total: 16UL << 30, Available: 4UL << 30, Committed: 20UL << 30, CommitLimit: 32UL << 30, Cached: 3UL << 30);
        Check.Equal(12UL << 30, memory.Used);
        Check.Near(0.75, memory.UsedFraction);
        Check.Equal(0UL, (memory with { Available = 20UL << 30 }).Used, "사용 가능이 전체보다 크게 읽혀도 음수가 되지 않음");
        Check.Near(0.25, new DiskReading("C:", 1000, 750, 0, 0).UsedFraction);
    }
}

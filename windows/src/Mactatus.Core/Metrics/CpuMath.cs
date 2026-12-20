using System.Buffers.Binary;
using System.Globalization;
using System.Text.RegularExpressions;

namespace Mactatus.Core.Metrics;

/// <summary>
/// 성능 카운터 <c>\Processor Information(*)\% Processor Utility</c>(작업 관리자가 쓰는 값) 계산.
/// 인스턴스 이름은 "그룹,번호"("0,3")이고 "_Total", "0,_Total"은 합계다.
/// </summary>
public static class CpuMath
{
    /// <summary>"0,3" → (0, 3). 합계 인스턴스는 null.</summary>
    public static (int Group, int Number)? ParseInstance(string instance)
    {
        var comma = instance.IndexOf(',');
        if (comma <= 0) return null;
        return int.TryParse(instance.AsSpan(0, comma), NumberStyles.None, CultureInfo.InvariantCulture, out var group)
            && int.TryParse(instance.AsSpan(comma + 1), NumberStyles.None, CultureInfo.InvariantCulture, out var number)
            ? (group, number)
            : null;
    }

    /// <summary>
    /// 카운터 값(%)으로 CPU 사용률을 만든다. 효율·성능 코어와 물리 코어 번호는 <paramref name="topology"/>에서 읽는다.
    /// <paramref name="privileged"/>는 <c>% Privileged Utility</c>(커널 모드, 없으면 사용자·시스템을 나누지 않음).
    /// </summary>
    public static CpuReading? Reading(
        IReadOnlyDictionary<string, double> utility,
        IReadOnlyDictionary<string, double>? privileged,
        IReadOnlyDictionary<(int Group, int Number), CoreTopology> topology)
    {
        var cores = utility
            .Select(pair => (Id: ParseInstance(pair.Key), Value: pair.Value))
            .Where(item => item.Id is not null)
            .OrderBy(item => item.Id!.Value.Group)
            .ThenBy(item => item.Id!.Value.Number)
            .Select((item, index) => topology.TryGetValue(item.Id!.Value, out var place)
                ? new CoreReading(index, place.Kind, Fraction(item.Value), place.Core)
                : new CoreReading(index, CoreKind.Unknown, Fraction(item.Value)))
            .ToList();
        double? totalPercent = utility.TryGetValue("_Total", out var total) ? total
            : cores.Count > 0 ? cores.Average(core => core.Usage) * 100
            : null;
        if (totalPercent is not { } value || double.IsNaN(value)) return null;

        var totalFraction = Fraction(value);
        var system = privileged is not null && privileged.TryGetValue("_Total", out var kernel) ? Math.Min(Fraction(kernel), totalFraction) : 0;
        return new CpuReading(totalFraction, totalFraction - system, system, cores);
    }

    /// <summary>
    /// 성능 카운터를 못 읽을 때(카운터가 꺼졌거나 망가진 PC, Wine)의 대체 계산: <c>GetSystemTimes</c> 누적 시간의 차이.
    /// 커널 시간에 유휴 시간이 들어 있다. 코어별 값과 클럭 보정(% Processor Utility)은 없다.
    /// </summary>
    public static CpuReading? Reading(SystemTimes previous, SystemTimes current)
    {
        if (current.Idle < previous.Idle || current.Kernel < previous.Kernel || current.User < previous.User) return null;
        var idle = current.Idle - previous.Idle;
        var kernel = current.Kernel - previous.Kernel;
        var user = current.User - previous.User;
        var elapsed = kernel + user;
        if (elapsed == 0 || idle > kernel) return null;
        var system = (double)(kernel - idle) / elapsed;
        var userFraction = (double)user / elapsed;
        return new CpuReading(system + userFraction, userFraction, system, []);
    }

    /// <summary>% → 0~1(터보로 100을 넘는 값은 작업 관리자처럼 100으로 자른다).</summary>
    private static double Fraction(double percent) => double.IsNaN(percent) ? 0 : Math.Clamp(percent / 100, 0, 1);
}

/// <summary><c>GetSystemTimes</c>가 주는 모든 프로세서의 누적 시간(100ns). 커널 시간에 유휴 시간이 들어 있다.</summary>
public readonly record struct SystemTimes(ulong Idle, ulong Kernel, ulong User);

/// <summary>
/// 성능 카운터 <c>\GPU Engine(*)\Utilization Percentage</c>. 인스턴스는 프로세스 × 엔진
/// ("pid_1234_luid_0x00000000_0x0000D1C2_phys_0_eng_3_engtype_3D")이라,
/// 엔진마다 프로세스 값을 더한 뒤 가장 바쁜 엔진을 쓴다(작업 관리자의 GPU 값과 같은 방식).
/// </summary>
public static partial class GpuMath
{
    public static string? EngineKey(string instance)
    {
        var match = Engine().Match(instance);
        return match.Success ? match.Value.ToLowerInvariant() : null;
    }

    /// <summary>0~1. 카운터가 없으면(가상 머신 등) null.</summary>
    public static double? Utilization(IEnumerable<KeyValuePair<string, double>> values)
    {
        var engines = new Dictionary<string, double>(StringComparer.Ordinal);
        foreach (var (instance, value) in values)
        {
            if (EngineKey(instance) is not { } key || double.IsNaN(value)) continue;
            engines[key] = engines.GetValueOrDefault(key) + Math.Max(value, 0);
        }
        return engines.Count == 0 ? null : Math.Clamp(engines.Values.Max() / 100, 0, 1);
    }

    [GeneratedRegex(@"luid_0x[0-9a-f]+_0x[0-9a-f]+_phys_\d+_eng_\d+", RegexOptions.IgnoreCase)]
    private static partial Regex Engine();
}

/// <summary>논리 프로세서가 속한 물리 코어(나온 차례대로 0부터 매긴 번호)와 그 코어의 종류.</summary>
public readonly record struct CoreTopology(CoreKind Kind, int Core);

/// <summary>
/// <c>GetLogicalProcessorInformationEx(RelationProcessorCore)</c> 결과에서 코어 배치를 읽는다.
/// 항목 하나가 물리 코어 하나이고(SMT면 논리 프로세서 2개), EfficiencyClass가 클수록 성능 코어다.
/// 모든 코어가 같으면(하이브리드가 아니면) 종류를 나누지 않는다.
/// </summary>
public static class ProcessorTopology
{
    public const int RelationProcessorCore = 0;

    // SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX: Relationship(4) · Size(4) · PROCESSOR_RELATIONSHIP
    // PROCESSOR_RELATIONSHIP: Flags(1) · EfficiencyClass(1) · Reserved(20) · GroupCount(2) · GROUP_AFFINITY[GroupCount]
    // GROUP_AFFINITY: Mask(8) · Group(2) · Reserved(6) = 16바이트
    private const int EfficiencyOffset = 9;
    private const int GroupCountOffset = 30;
    private const int GroupMaskOffset = 32;
    private const int GroupAffinitySize = 16;

    public static Dictionary<(int Group, int Number), CoreTopology> Parse(ReadOnlySpan<byte> buffer)
    {
        var places = new Dictionary<(int Group, int Number), (byte Efficiency, int Core)>();
        var core = 0;
        var offset = 0;
        while (offset + GroupMaskOffset <= buffer.Length)
        {
            var relationship = BinaryPrimitives.ReadInt32LittleEndian(buffer[offset..]);
            var size = BinaryPrimitives.ReadInt32LittleEndian(buffer[(offset + 4)..]);
            if (size < GroupMaskOffset || size > buffer.Length - offset) break;
            if (relationship == RelationProcessorCore)
            {
                var efficiency = buffer[offset + EfficiencyOffset];
                var groupCount = BinaryPrimitives.ReadUInt16LittleEndian(buffer[(offset + GroupCountOffset)..]);
                for (var index = 0; index < groupCount; index++)
                {
                    var affinity = offset + GroupMaskOffset + index * GroupAffinitySize;
                    if (affinity + GroupAffinitySize > offset + size) break;
                    var mask = BinaryPrimitives.ReadUInt64LittleEndian(buffer[affinity..]);
                    var group = BinaryPrimitives.ReadUInt16LittleEndian(buffer[(affinity + 8)..]);
                    for (var bit = 0; bit < 64; bit++)
                    {
                        if (((mask >> bit) & 1) != 0) places[(group, bit)] = (efficiency, core);
                    }
                }
                core++;
            }
            offset += size;
        }
        if (places.Count == 0) return [];
        var highest = places.Values.Max(place => place.Efficiency);
        var hybrid = places.Values.Min(place => place.Efficiency) != highest;
        return places.ToDictionary(
            pair => pair.Key,
            pair => new CoreTopology(
                !hybrid ? CoreKind.Unknown : pair.Value.Efficiency == highest ? CoreKind.Performance : CoreKind.Efficiency,
                pair.Value.Core));
    }
}

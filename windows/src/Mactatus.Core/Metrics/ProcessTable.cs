// 비공식: NtQuerySystemInformation(SystemProcessInformation = 5) 결과의 프로세스별 CPU 시간.
// UserTime(0x28)·KernelTime(0x30)은 공식 문서에서 "Reserved1"로 가려진 자리라 64비트 Windows 10·11의 알려진 배치를 쓴다.
// Wine 9.0(2026-12-17)에서는 읽혔지만 실제 Windows에서는 아직 확인하지 못했다. 읽은 값이 이상하면 프로세스 목록만 비게 된다.
using System.Buffers.Binary;
using System.Text;

namespace Mactatus.Core.Metrics;

/// <summary>프로세스 하나. CpuTime은 사용자 + 커널 시간(100ns 단위).</summary>
public readonly record struct ProcessEntry(int Pid, string Name, long CpuTime);

/// <summary>같은 실행 파일끼리 합친 CPU 사용량. TopPid는 그중 가장 많이 쓴 프로세스(경로·이름을 찾을 때 쓴다).</summary>
public sealed record ProcessGroupUsage(string ImageName, double CpuPercent, int ProcessCount, int TopPid);

public static class ProcessTable
{
    public const int SystemProcessInformation = 5;

    // SYSTEM_PROCESS_INFORMATION(64비트)
    private const int UserTimeOffset = 0x28;
    private const int KernelTimeOffset = 0x30;
    private const int ImageNameOffset = 0x38; // UNICODE_STRING: Length(2) · MaximumLength(2) · 채움(4) · Buffer(8)
    private const int ProcessIdOffset = 0x50;
    private const int MinimumEntrySize = 0x58;

    /// <summary>
    /// 버퍼의 프로세스 목록(NextEntryOffset으로 이어진다). 이름 문자열은 버퍼 안을 가리키는 주소라
    /// 버퍼가 놓인 주소(<paramref name="baseAddress"/>)를 빼서 위치를 구한다. pid 0(유휴)은 뺀다.
    /// </summary>
    public static List<ProcessEntry> Parse(ReadOnlySpan<byte> buffer, ulong baseAddress)
    {
        var entries = new List<ProcessEntry>();
        var offset = 0;
        while (offset >= 0 && offset <= buffer.Length - MinimumEntrySize)
        {
            var entry = buffer[offset..];
            var next = BinaryPrimitives.ReadUInt32LittleEndian(entry);
            var pid = BinaryPrimitives.ReadUInt64LittleEndian(entry[ProcessIdOffset..]);
            var time = BinaryPrimitives.ReadInt64LittleEndian(entry[UserTimeOffset..]) + BinaryPrimitives.ReadInt64LittleEndian(entry[KernelTimeOffset..]);
            var nameLength = BinaryPrimitives.ReadUInt16LittleEndian(entry[ImageNameOffset..]);
            var namePointer = BinaryPrimitives.ReadUInt64LittleEndian(entry[(ImageNameOffset + 8)..]);
            var name = "";
            if (nameLength > 0 && nameLength % 2 == 0 && namePointer >= baseAddress && namePointer - baseAddress <= (ulong)(buffer.Length - nameLength))
                name = Encoding.Unicode.GetString(buffer.Slice((int)(namePointer - baseAddress), nameLength));
            if (pid is > 0 and <= int.MaxValue && time >= 0) entries.Add(new ProcessEntry((int)pid, name, time));
            if (next == 0 || next > int.MaxValue - offset) break;
            offset += (int)next;
        }
        return entries;
    }
}

/// <summary>두 번 읽은 CPU 시간의 차이로 프로그램별 사용률을 구한다.</summary>
public sealed class ProcessCpuTracker
{
    private Dictionary<int, ProcessEntry> previous = [];
    private long previousTimestamp;

    /// <param name="entries">이번에 읽은 프로세스 목록</param>
    /// <param name="timestamp">측정 시각(100ns 단위, 단조 증가하는 시계)</param>
    /// <param name="processorCount">논리 프로세서 수(작업 관리자처럼 전체 CPU 기준 %로 나눈다)</param>
    /// <param name="limit">돌려줄 최대 개수</param>
    public IReadOnlyList<ProcessGroupUsage> Update(IReadOnlyList<ProcessEntry> entries, long timestamp, int processorCount, int limit)
    {
        var current = new Dictionary<int, ProcessEntry>(entries.Count);
        foreach (var entry in entries) current[entry.Pid] = entry;
        var elapsed = timestamp - previousTimestamp;
        var before = previous;
        var first = previousTimestamp == 0;
        previous = current;
        previousTimestamp = timestamp;
        if (first || elapsed <= 0 || processorCount <= 0) return [];

        var capacity = (double)elapsed * processorCount;
        var groups = new Dictionary<string, Group>(StringComparer.OrdinalIgnoreCase);
        foreach (var entry in current.Values)
        {
            if (entry.Name.Length == 0) continue;
            // 같은 pid라도 이름이 다르면 그사이 새로 뜬 프로세스다
            var delta = before.TryGetValue(entry.Pid, out var old) && old.Name == entry.Name && entry.CpuTime >= old.CpuTime
                ? entry.CpuTime - old.CpuTime
                : 0;
            if (!groups.TryGetValue(entry.Name, out var group)) groups[entry.Name] = group = new Group(entry.Name, entry.Pid);
            group.Delta += delta;
            group.Count += 1;
            if (delta > group.TopDelta) (group.TopPid, group.TopDelta) = (entry.Pid, delta);
        }
        return groups.Values
            .Select(group => new ProcessGroupUsage(group.Name, group.Delta / capacity * 100, group.Count, group.TopPid))
            .Where(usage => usage.CpuPercent >= 0.1)
            .OrderByDescending(usage => usage.CpuPercent)
            .ThenBy(usage => usage.ImageName, StringComparer.OrdinalIgnoreCase)
            .Take(limit)
            .ToList();
    }

    private sealed class Group(string name, int pid)
    {
        public string Name { get; } = name;
        public long Delta { get; set; }
        public int Count { get; set; }
        public int TopPid { get; set; } = pid;
        public long TopDelta { get; set; } = -1;
    }
}

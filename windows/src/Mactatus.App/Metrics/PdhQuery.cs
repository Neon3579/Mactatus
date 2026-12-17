using System.Runtime.InteropServices;
using Mactatus.App.Interop;

namespace Mactatus.App.Metrics;

/// <summary>
/// 성능 카운터(PDH) 쿼리. 카운터는 영어 이름으로 넣는다(PdhAddEnglishCounter라 한국어 Windows에서도 같은 이름).
/// 비율 카운터는 두 번 모아야 값이 나오므로 처음 한 번은 null을 돌려준다.
/// </summary>
internal sealed unsafe class PdhQuery : IDisposable
{
    private const uint PDH_MORE_DATA = 0x800007D2;
    private const uint PDH_FMT_DOUBLE = 0x00000200;
    private const uint PDH_FMT_NOCAP100 = 0x00008000;

    // PDH_FMT_COUNTERVALUE_ITEM_W: 이름 포인터 · PDH_FMT_COUNTERVALUE(CStatus(4) · 값(8, 8바이트 정렬))
    // 값이 8바이트 정렬이라 32·64비트 모두 CStatus는 8, 값은 16, 항목 크기는 24다
    private const int StatusOffset = 8;
    private const int ValueOffset = 16;
    private const int ItemSize = 24;

    private readonly Dictionary<string, nint> counters = new(StringComparer.Ordinal);
    private nint query;

    // 이름 문자열이 같은 버퍼 안에 들어오므로 GC가 옮기지 않는 메모리를 쓴다
    private byte* buffer;
    private int bufferSize;

    private PdhQuery(nint query) => this.query = query;

    /// <summary>쿼리를 연다. 카운터를 하나도 못 넣으면(카운터가 꺼진 PC 등) null.</summary>
    public static PdhQuery? Open(params string[] paths)
    {
        if (Native.PdhOpenQuery(null, 0, out var handle) != 0) return null;
        var result = new PdhQuery(handle);
        foreach (var path in paths)
        {
            if (Native.PdhAddEnglishCounter(handle, path, 0, out var counter) == 0) result.counters[path] = counter;
            else Core.Log.Error("metrics", $"성능 카운터를 찾지 못했어요: {path}");
        }
        if (result.counters.Count > 0) return result;
        result.Dispose();
        return null;
    }

    public bool Has(string path) => counters.ContainsKey(path);

    /// <summary>지금 값을 모은다(비율은 직전에 모은 때와의 차이로 계산된다).</summary>
    public bool Collect() => query != 0 && Native.PdhCollectQueryData(query) == 0;

    /// <summary>인스턴스 이름 → 값. 아직 값이 없거나 실패하면 null.</summary>
    public Dictionary<string, double>? Read(string path)
    {
        if (query == 0 || !counters.TryGetValue(path, out var counter)) return null;
        for (var attempt = 0; attempt < 3; attempt++)
        {
            var size = bufferSize;
            var status = Native.PdhGetFormattedCounterArray(counter, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, ref size, out var count, buffer);
            if (status == PDH_MORE_DATA)
            {
                Grow(Math.Max(size, bufferSize * 2));
                continue;
            }
            if (status != 0) return null;
            var values = new Dictionary<string, double>(count, StringComparer.Ordinal);
            for (var index = 0; index < count; index++)
            {
                var item = buffer + index * ItemSize;
                var name = *(char**)item;
                var itemStatus = *(uint*)(item + StatusOffset);
                // PDH_CSTATUS_VALID_DATA(0) · PDH_CSTATUS_NEW_DATA(1)만 쓴다
                if (name == null || itemStatus > 1) continue;
                values[new string(name)] = *(double*)(item + ValueOffset);
            }
            return values;
        }
        return null;
    }

    /// <summary>인스턴스가 하나뿐인 카운터(예: _Total)의 값.</summary>
    public double? ReadSingle(string path) => Read(path) is { Count: > 0 } values ? values.Values.First() : null;

    private void Grow(int size)
    {
        if (buffer != null) NativeMemory.Free(buffer);
        bufferSize = Math.Max(size, 4096);
        buffer = (byte*)NativeMemory.Alloc((nuint)bufferSize);
    }

    public void Dispose()
    {
        if (query != 0)
        {
            Native.PdhCloseQuery(query);
            query = 0;
        }
        if (buffer != null)
        {
            NativeMemory.Free(buffer);
            buffer = null;
            bufferSize = 0;
        }
    }
}

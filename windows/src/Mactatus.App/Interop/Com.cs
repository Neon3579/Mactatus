using System.Runtime.InteropServices;

namespace Mactatus.App.Interop;

/// <summary>
/// COM·WinRT 객체를 가상 함수 표(vtable)의 칸 번호로 직접 부른다. NuGet의 WinRT 투영 라이브러리 없이
/// Windows 미디어 세션과 셸 그림을 쓰려고 만들었다. 칸 번호는 C:\Windows\System32\WinMetadata의
/// 메타데이터(인터페이스에 선언된 순서 + IUnknown 3칸 + IInspectable 3칸)에서 읽었다.
/// 모든 호출은 실패하면 0·null을 돌려준다(앱이 죽지 않게).
/// </summary>
internal static unsafe class Com
{
    public const int E_NOINTERFACE = unchecked((int)0x80004002);

    public static readonly Guid IID_IUnknown = new("00000000-0000-0000-C000-000000000046");
    public static readonly Guid IID_IAgileObject = new("94EA2B94-E9CC-49E0-C0FF-EE64CA8F5B90");
    public static readonly Guid IID_IStream = new("0000000C-0000-0000-C000-000000000046");
    public static readonly Guid IID_IAsyncInfo = new("00000036-0000-0000-C000-000000000046");

    /// <summary>객체의 <paramref name="slot"/>번째 메서드 주소.</summary>
    public static void* Slot(nint instance, int slot) => (*(void***)instance)[slot];

    public static void AddRef(nint instance)
    {
        if (instance != 0) ((delegate* unmanaged<nint, uint>)Slot(instance, 1))(instance);
    }

    public static void Release(nint instance)
    {
        if (instance != 0) ((delegate* unmanaged<nint, uint>)Slot(instance, 2))(instance);
    }

    public static nint QueryInterface(nint instance, in Guid iid)
    {
        if (instance == 0) return 0;
        nint result = 0;
        fixed (Guid* id = &iid)
        {
            var hr = ((delegate* unmanaged<nint, Guid*, nint*, int>)Slot(instance, 0))(instance, id, &result);
            return hr == 0 ? result : 0;
        }
    }

    /// <summary>객체를 돌려주는 속성·인자 없는 메서드(예: GetPlaybackInfo, TryPlayAsync). 없으면 0.</summary>
    public static nint GetObject(nint instance, int slot)
    {
        if (instance == 0) return 0;
        nint result = 0;
        var hr = ((delegate* unmanaged<nint, nint*, int>)Slot(instance, slot))(instance, &result);
        return hr == 0 ? result : 0;
    }

    /// <summary>64비트 정수 하나를 받고 객체를 돌려주는 메서드(TryChangePlaybackPositionAsync).</summary>
    public static nint CallObject(nint instance, int slot, long argument)
    {
        if (instance == 0) return 0;
        nint result = 0;
        var hr = ((delegate* unmanaged<nint, long, nint*, int>)Slot(instance, slot))(instance, argument, &result);
        return hr == 0 ? result : 0;
    }

    public static string? GetString(nint instance, int slot)
    {
        if (instance == 0) return null;
        nint value = 0;
        var hr = ((delegate* unmanaged<nint, nint*, int>)Slot(instance, slot))(instance, &value);
        if (hr != 0) return null;
        try
        {
            return HString.Read(value);
        }
        finally
        {
            if (value != 0) Native.WindowsDeleteString(value);
        }
    }

    public static int? GetInt32(nint instance, int slot) => Get<int>(instance, slot);

    public static long? GetInt64(nint instance, int slot) => Get<long>(instance, slot);

    public static double? GetDouble(nint instance, int slot) => Get<double>(instance, slot);

    /// <summary>WinRT boolean은 1바이트다.</summary>
    public static bool? GetBool(nint instance, int slot) => Get<byte>(instance, slot) is { } value ? value != 0 : null;

    private static T? Get<T>(nint instance, int slot) where T : unmanaged
    {
        if (instance == 0) return null;
        T value = default;
        var hr = ((delegate* unmanaged<nint, T*, int>)Slot(instance, slot))(instance, &value);
        return hr == 0 ? value : null;
    }

    /// <summary>이벤트 처리기를 단다(add_Xxx). 실패하면 null.</summary>
    public static long? AddHandler(nint instance, int slot, nint handler)
    {
        if (instance == 0 || handler == 0) return null;
        long token = 0;
        var hr = ((delegate* unmanaged<nint, nint, long*, int>)Slot(instance, slot))(instance, handler, &token);
        return hr == 0 ? token : null;
    }

    public static void RemoveHandler(nint instance, int slot, long token)
    {
        if (instance != 0) ((delegate* unmanaged<nint, long, int>)Slot(instance, slot))(instance, token);
    }

    /// <summary>
    /// IAsyncOperation&lt;객체&gt;가 끝날 때까지 기다렸다가 결과를 받는다(전용 스레드에서만 부른다).
    /// 완료 처리기를 만드는 대신 IAsyncInfo.Status를 짧게 자주 본다(보통 몇 밀리초 안에 끝난다).
    /// 연산 객체는 여기서 놓는다.
    /// </summary>
    public static nint Await(nint operation, TimeSpan timeout)
    {
        if (operation == 0) return 0;
        var info = QueryInterface(operation, IID_IAsyncInfo);
        try
        {
            if (info == 0) return 0;
            var deadline = Environment.TickCount64 + (long)timeout.TotalMilliseconds;
            while (true)
            {
                // IAsyncInfo: 6 Id · 7 Status(0 진행 중 · 1 완료 · 2 취소 · 3 오류) · 8 ErrorCode · 9 Cancel · 10 Close
                var status = GetInt32(info, 7);
                if (status == 1) return GetObject(operation, 8);
                if (status is null or 2 or 3) return 0;
                if (Environment.TickCount64 > deadline)
                {
                    ((delegate* unmanaged<nint, int>)Slot(info, 9))(info);
                    return 0;
                }
                Thread.Sleep(5);
            }
        }
        finally
        {
            Release(info);
            Release(operation);
        }
    }

    /// <summary>COM IStream을 끝까지 읽는다(최대 <paramref name="limit"/>바이트, 넘으면 null).</summary>
    public static byte[]? ReadStream(nint stream, int limit)
    {
        if (stream == 0) return null;
        using var buffer = new MemoryStream();
        var chunk = new byte[64 * 1024];
        fixed (byte* pointer = chunk)
        {
            while (true)
            {
                uint read = 0;
                // ISequentialStream::Read(void* pv, ULONG cb, ULONG* pcbRead)
                var hr = ((delegate* unmanaged<nint, byte*, uint, uint*, int>)Slot(stream, 3))(stream, pointer, (uint)chunk.Length, &read);
                if (hr < 0) return null;
                if (read == 0) break;
                buffer.Write(chunk, 0, (int)read);
                if (buffer.Length > limit) return null;
                if (hr == 1) break; // S_FALSE: 끝
            }
        }
        return buffer.ToArray();
    }
}

/// <summary>WinRT 문자열(HSTRING).</summary>
internal static unsafe class HString
{
    public static string? Read(nint hstring)
    {
        if (hstring == 0) return "";
        var buffer = Native.WindowsGetStringRawBuffer(hstring, out var length);
        return buffer is null ? "" : new string(buffer, 0, (int)length);
    }

    /// <summary>문자열을 만들어 <paramref name="use"/>에 넘기고 지운다.</summary>
    public static T With<T>(string text, Func<nint, T> use)
    {
        nint hstring;
        fixed (char* chars = text)
        {
            if (Native.WindowsCreateString(chars, (uint)text.Length, out hstring) != 0) hstring = 0;
        }
        try
        {
            return use(hstring);
        }
        finally
        {
            if (hstring != 0) Native.WindowsDeleteString(hstring);
        }
    }
}

/// <summary>
/// 알림을 받는 COM 객체를 직접 만든다: WinRT 이벤트 처리기(TypedEventHandler&lt;보낸 쪽, 인자&gt;)와
/// Core Audio 알림(IAudioEndpointVolumeCallback · IMMNotificationClient) 같은 것.
/// IUnknown · 그 인터페이스 · IAgileObject(아무 스레드에서 불러도 됨)만 알려 준다.
/// 알림이 오면 등록한 대리자를 부른다(알림을 보낸 쪽 스레드에서). 인자는 this 뒤의 두 개까지 넘긴다(Action&lt;nint&gt; 등).
/// </summary>
internal static unsafe class ComEventHandler
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Block
    {
        public void** Vtable;
        public int References;
        public nint Target;
        public Guid Iid;
    }

    private static readonly Dictionary<(int Slots, int InvokeSlot), nint> Tables = [];

    /// <summary>
    /// 칸 <paramref name="slots"/>개짜리 표. 0~2는 IUnknown, <paramref name="invokeSlot"/>은 대리자를 부르고,
    /// 나머지는 아무것도 하지 않고 성공(S_OK)을 돌려준다. 같은 모양의 표는 한 번만 만든다(앱이 끝날 때까지 둔다).
    /// </summary>
    private static void** Vtable(int slots, int invokeSlot)
    {
        lock (Tables)
        {
            if (Tables.TryGetValue((slots, invokeSlot), out var known)) return (void**)known;
            var table = (void**)NativeMemory.Alloc((nuint)(slots * sizeof(void*)));
            table[0] = (delegate* unmanaged<Block*, Guid*, nint*, int>)&QueryInterface;
            table[1] = (delegate* unmanaged<Block*, uint>)&AddRef;
            table[2] = (delegate* unmanaged<Block*, uint>)&Release;
            for (var slot = 3; slot < slots; slot++)
                table[slot] = slot == invokeSlot ? (delegate* unmanaged<Block*, nint, nint, int>)&Invoke : (delegate* unmanaged<Block*, nint, nint, int>)&Ignore;
            Tables[(slots, invokeSlot)] = (nint)table;
            return table;
        }
    }

    /// <summary>참조 1개를 가진 처리기(메서드 하나짜리)를 만든다. 다 쓰면 <see cref="Com.Release"/>로 놓는다.</summary>
    public static nint Create(Guid iid, Action action) => Create(iid, action, 4, 3);

    /// <summary>알림 데이터 포인터(첫 인자)를 받는 처리기(IAudioEndpointVolumeCallback.OnNotify).</summary>
    public static nint Create(Guid iid, Action<nint> action) => Create(iid, action, 4, 3);

    /// <summary>
    /// 메서드가 여러 개인 인터페이스에서 <paramref name="invokeSlot"/>번 칸 하나만 받는 처리기
    /// (IMMNotificationClient.OnDefaultDeviceChanged 등). 인자는 64비트로 넘어오므로 32비트 값은 잘라 쓴다.
    /// </summary>
    public static nint Create(Guid iid, Delegate action, int slots, int invokeSlot)
    {
        var block = (Block*)NativeMemory.AllocZeroed((nuint)sizeof(Block));
        block->Vtable = Vtable(slots, invokeSlot);
        block->References = 1;
        block->Target = GCHandle.ToIntPtr(GCHandle.Alloc(action));
        block->Iid = iid;
        return (nint)block;
    }

    [UnmanagedCallersOnly]
    private static int QueryInterface(Block* self, Guid* iid, nint* result)
    {
        if (*iid == Com.IID_IUnknown || *iid == self->Iid || *iid == Com.IID_IAgileObject)
        {
            Interlocked.Increment(ref self->References);
            *result = (nint)self;
            return 0;
        }
        *result = 0;
        return Com.E_NOINTERFACE;
    }

    [UnmanagedCallersOnly]
    private static uint AddRef(Block* self) => (uint)Interlocked.Increment(ref self->References);

    [UnmanagedCallersOnly]
    private static uint Release(Block* self)
    {
        var count = Interlocked.Decrement(ref self->References);
        if (count == 0)
        {
            GCHandle.FromIntPtr(self->Target).Free();
            NativeMemory.Free(self);
        }
        return (uint)Math.Max(count, 0);
    }

    [UnmanagedCallersOnly]
    private static int Invoke(Block* self, nint first, nint second)
    {
        try
        {
            switch (GCHandle.FromIntPtr(self->Target).Target)
            {
                case Action action:
                    action();
                    break;
                case Action<nint> action:
                    action(first);
                    break;
                case Action<nint, nint> action:
                    action(first, second);
                    break;
            }
        }
        catch (Exception error)
        {
            Core.Log.Error("com", $"알림 처리 실패: {error.GetType().Name}");
        }
        return 0;
    }

    [UnmanagedCallersOnly]
    private static int Ignore(Block* self, nint first, nint second) => 0;
}

/// <summary>COM이 필요한 일을 한 스레드에서 차례로 한다(셸 그림은 STA, WinRT 미디어는 MTA).</summary>
internal sealed class ComThread : IDisposable
{
    private readonly System.Collections.Concurrent.BlockingCollection<Action> work = new();
    private readonly Thread thread;

    public ComThread(string name, ApartmentState apartment, Action? setup = null, Action? teardown = null)
    {
        thread = new Thread(() =>
        {
            setup?.Invoke();
            try
            {
                foreach (var item in work.GetConsumingEnumerable())
                {
                    try
                    {
                        item();
                    }
                    catch (Exception error)
                    {
                        Core.Log.Error("com", $"{name} 작업 실패: {error.GetType().Name}");
                    }
                }
            }
            finally
            {
                teardown?.Invoke();
            }
        })
        {
            Name = name,
            IsBackground = true,
        };
        thread.SetApartmentState(apartment);
        thread.Start();
    }

    public bool IsCurrent => Thread.CurrentThread == thread;

    public void Post(Action action)
    {
        try
        {
            work.Add(action);
        }
        catch (InvalidOperationException)
        {
            // 이미 닫힘
        }
    }

    public Task<T> Run<T>(Func<T> function)
    {
        var completion = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        Post(() =>
        {
            try
            {
                completion.SetResult(function());
            }
            catch (Exception error)
            {
                completion.SetException(error);
            }
        });
        return completion.Task;
    }

    /// <summary>더 받지 않고, 하던 일은 기다리지 않는다(멈춘 스레드를 놓아줄 때). 하던 일이 끝나면 스레드도 끝난다.</summary>
    public void Abandon()
    {
        try
        {
            work.CompleteAdding();
        }
        catch (ObjectDisposedException)
        {
            // 이미 닫힘
        }
    }

    public void Dispose()
    {
        work.CompleteAdding();
        // 끝나지 않은 작업이 있으면 목록을 남겨 둔다(스레드가 아직 읽는 중)
        if (!IsCurrent && thread.Join(TimeSpan.FromSeconds(2))) work.Dispose();
    }
}

using Mactatus.Core;
using Mactatus.Core.Island;
using Mactatus.Core.Platform;

namespace Mactatus.App.Interop;

/// <summary>
/// 지금 재생 중인 음악·동영상(Windows 미디어 세션, 볼륨 창에 나오는 것과 같은 정보)을 읽고 재생을 제어한다.
/// 문서화된 WinRT API(Windows.Media.Control)를 투영 라이브러리 없이 vtable 칸 번호로 부른다(<see cref="Com"/>).
/// 칸 번호는 Windows 11 10.0.26300의 Windows.Media.winmd에서 읽었다. 모든 호출은 전용 MTA 스레드에서 한다.
/// 세션 관리자를 만들지 못하면(Windows 10 일부 버전 등) <see cref="Available"/>이 false가 되고 음악 모듈만 숨긴다.
/// </summary>
internal sealed class MediaSessions : IDisposable
{
    private const string ManagerClass = "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager";

    private static readonly Guid ManagerStatics = new("2050C4EE-11A0-57DE-AED7-C97C70338245");
    private static readonly Guid ManagerIid = new("CACE8EAC-E86E-504A-AB31-5FF8FF1BCE49");
    private static readonly Guid SessionIid = new("7148C835-9B14-5AE2-AB85-DC9B1C14E1A8");

    private static readonly string ManagerSignature = WinRTGuid.RuntimeClass(ManagerClass, ManagerIid);
    private static readonly string SessionSignature = WinRTGuid.RuntimeClass("Windows.Media.Control.GlobalSystemMediaTransportControlsSession", SessionIid);

    private static readonly Guid CurrentSessionChangedHandler = WinRTGuid.TypedEventHandlerOf(ManagerSignature,
        WinRTGuid.RuntimeClass("Windows.Media.Control.CurrentSessionChangedEventArgs", new("6969CB39-0BFA-5FE0-8D73-09CC5E5408E1")));
    private static readonly Guid MediaPropertiesChangedHandler = WinRTGuid.TypedEventHandlerOf(SessionSignature,
        WinRTGuid.RuntimeClass("Windows.Media.Control.MediaPropertiesChangedEventArgs", new("7D3741CB-ADF0-5CEF-91BA-CFABCDD77678")));
    private static readonly Guid PlaybackInfoChangedHandler = WinRTGuid.TypedEventHandlerOf(SessionSignature,
        WinRTGuid.RuntimeClass("Windows.Media.Control.PlaybackInfoChangedEventArgs", new("786756C2-BC0D-50A5-8807-054291FEF139")));
    private static readonly Guid TimelinePropertiesChangedHandler = WinRTGuid.TypedEventHandlerOf(SessionSignature,
        WinRTGuid.RuntimeClass("Windows.Media.Control.TimelinePropertiesChangedEventArgs", new("29033A2F-C923-5A77-BCAF-055FF415AD32")));

    // GlobalSystemMediaTransportControlsSessionManager
    private const int ManagerGetCurrentSession = 6;
    private const int ManagerAddCurrentSessionChanged = 8;
    private const int ManagerRemoveCurrentSessionChanged = 9;

    // GlobalSystemMediaTransportControlsSession
    private const int SessionAppId = 6;
    private const int SessionTryGetMediaProperties = 7;
    private const int SessionGetTimeline = 8;
    private const int SessionGetPlaybackInfo = 9;
    private const int SessionTrySkipNext = 16;
    private const int SessionTrySkipPrevious = 17;
    private const int SessionTryTogglePlayPause = 20;
    private const int SessionTryChangePosition = 24;
    private const int SessionAddTimelineChanged = 25;
    private const int SessionRemoveTimelineChanged = 26;
    private const int SessionAddPlaybackInfoChanged = 27;
    private const int SessionRemovePlaybackInfoChanged = 28;
    private const int SessionAddMediaPropertiesChanged = 29;
    private const int SessionRemoveMediaPropertiesChanged = 30;

    private readonly ComThread thread;
    private nint manager;
    private nint managerHandler;
    private long? managerToken;
    private nint session;
    private readonly List<(int Remove, long Token, nint Handler)> sessionHandlers = [];
    private bool readPending;
    private bool thumbnailPending = true;
    private byte[]? thumbnail;
    private string thumbnailKey = "";
    private volatile bool disposed;

    public MediaSessions()
    {
        thread = new ComThread("Mactatus 미디어 세션", ApartmentState.MTA,
            setup: () => Native.RoInitialize(Native.RO_INIT_MULTITHREADED),
            teardown: Native.RoUninitialize);
    }

    /// <summary>세션 관리자를 만들었는지(만들기 전에는 true로 본다).</summary>
    public bool Available { get; private set; } = true;

    /// <summary>재생 정보가 바뀜(미디어 스레드에서 부른다. null = 재생 중인 것 없음).</summary>
    public event Action<NowPlaying?>? Changed;

    /// <summary>관리자를 만들 수 없음(미디어 스레드).</summary>
    public event Action? Unavailable;

    public void Start() => thread.Post(Initialize);

    public void TogglePlayPause() => thread.Post(() => Fire(SessionTryTogglePlayPause));

    public void Next() => thread.Post(() => Fire(SessionTrySkipNext));

    public void Previous() => thread.Post(() => Fire(SessionTrySkipPrevious));

    /// <summary>재생 위치를 옮긴다(곡 시작 기준).</summary>
    public void Seek(TimeSpan position) => thread.Post(() =>
    {
        if (session == 0) return;
        var timeline = Com.GetObject(session, SessionGetTimeline);
        var start = Com.GetInt64(timeline, 6) ?? 0;
        Com.Release(timeline);
        Com.Release(Com.CallObject(session, SessionTryChangePosition, start + position.Ticks));
    });

    private void Fire(int slot)
    {
        // 결과(IAsyncOperation<bool>)는 기다리지 않는다. 바뀐 상태는 이벤트로 다시 온다
        if (session != 0) Com.Release(Com.GetObject(session, slot));
    }

    private void Initialize()
    {
        var statics = HString.With(ManagerClass, name =>
            name != 0 && Native.RoGetActivationFactory(name, ManagerStatics, out var factory) == 0 ? factory : 0);
        if (statics == 0)
        {
            Fail("미디어 세션 관리자를 만들지 못했어요");
            return;
        }
        // RequestAsync — 6번째 칸
        manager = Com.Await(Com.GetObject(statics, 6), TimeSpan.FromSeconds(5));
        Com.Release(statics);
        if (manager == 0)
        {
            Fail("미디어 세션 관리자를 받지 못했어요");
            return;
        }
        managerHandler = ComEventHandler.Create(CurrentSessionChangedHandler, () => thread.Post(SwitchSession));
        managerToken = Com.AddHandler(manager, ManagerAddCurrentSessionChanged, managerHandler);
        if (managerToken is null) Log.Error("media", "현재 세션 바뀜 알림을 받지 못해요");
        SwitchSession();
    }

    private void Fail(string message)
    {
        Log.Error("media", message);
        Available = false;
        Unavailable?.Invoke();
    }

    /// <summary>시스템이 고른 "현재" 세션(볼륨 창에 나오는 것)으로 바꾸고 그 세션의 이벤트를 받는다.</summary>
    private void SwitchSession()
    {
        if (disposed || manager == 0) return;
        DetachSession();
        session = Com.GetObject(manager, ManagerGetCurrentSession);
        if (session != 0)
        {
            Attach(SessionAddMediaPropertiesChanged, SessionRemoveMediaPropertiesChanged, MediaPropertiesChangedHandler, thumbnail: true);
            Attach(SessionAddPlaybackInfoChanged, SessionRemovePlaybackInfoChanged, PlaybackInfoChangedHandler, thumbnail: false);
            Attach(SessionAddTimelineChanged, SessionRemoveTimelineChanged, TimelinePropertiesChangedHandler, thumbnail: false);
        }
        thumbnailPending = true;
        Read();
    }

    private void Attach(int add, int remove, Guid iid, bool thumbnail)
    {
        var handler = ComEventHandler.Create(iid, () => Schedule(thumbnail));
        if (Com.AddHandler(session, add, handler) is { } token) sessionHandlers.Add((remove, token, handler));
        else Com.Release(handler);
    }

    private void DetachSession()
    {
        foreach (var (remove, token, handler) in sessionHandlers)
        {
            Com.RemoveHandler(session, remove, token);
            Com.Release(handler);
        }
        sessionHandlers.Clear();
        Com.Release(session);
        session = 0;
    }

    /// <summary>이벤트는 한꺼번에 여러 개 오므로 잠깐 모았다가 한 번만 읽는다.</summary>
    private void Schedule(bool thumbnail)
    {
        if (thumbnail) thumbnailPending = true;
        thread.Post(() =>
        {
            if (readPending) return;
            readPending = true;
            thread.Post(() =>
            {
                Thread.Sleep(80);
                readPending = false;
                Read();
            });
        });
    }

    private void Read()
    {
        if (disposed) return;
        if (session == 0)
        {
            thumbnail = null;
            thumbnailKey = "";
            Changed?.Invoke(null);
            return;
        }
        var appId = Com.GetString(session, SessionAppId) ?? "";
        var properties = Com.Await(Com.GetObject(session, SessionTryGetMediaProperties), TimeSpan.FromSeconds(3));
        try
        {
            // MediaProperties: 6 Title · 9 Artist · 10 AlbumTitle · 15 Thumbnail
            var title = Com.GetString(properties, 6) ?? "";
            var artist = Com.GetString(properties, 9);
            var album = Com.GetString(properties, 10);
            var key = $"{appId}\n{title}\n{artist}\n{album}";
            if (thumbnailPending || key != thumbnailKey)
            {
                thumbnail = ReadThumbnail(properties);
                thumbnailKey = key;
                thumbnailPending = false;
            }

            var playing = new NowPlaying { AppId = appId, Title = title, Artist = artist, Album = album, Thumbnail = thumbnail };
            playing = WithPlayback(playing);
            playing = WithTimeline(playing);
            Changed?.Invoke(playing.Title.Length == 0 && !playing.IsPlaying ? null : playing);
        }
        finally
        {
            Com.Release(properties);
        }
    }

    private NowPlaying WithPlayback(NowPlaying playing)
    {
        var info = Com.GetObject(session, SessionGetPlaybackInfo);
        if (info == 0) return playing;
        try
        {
            // PlaybackInfo: 6 Controls · 7 PlaybackStatus(4 재생 · 5 일시 정지) · 10 PlaybackRate(IReference<double>)
            var status = Com.GetInt32(info, 7);
            var rateReference = Com.GetObject(info, 10);
            var rate = Com.GetDouble(rateReference, 6);
            Com.Release(rateReference);
            var controls = Com.GetObject(info, 6);
            try
            {
                // PlaybackControls: 6 Play · 7 Pause · 12 Next · 13 Previous · 16 PlayPauseToggle · 20 PlaybackPosition
                var canToggle = (Com.GetBool(controls, 16) ?? false) || (Com.GetBool(controls, 6) ?? false) || (Com.GetBool(controls, 7) ?? false);
                return playing with
                {
                    IsPlaying = status == 4,
                    PlaybackRate = rate is > 0 and < 16 ? rate.Value : 1,
                    CanPlayPause = controls == 0 || canToggle,
                    CanNext = controls == 0 || (Com.GetBool(controls, 12) ?? false),
                    CanPrevious = controls == 0 || (Com.GetBool(controls, 13) ?? false),
                    CanSeek = Com.GetBool(controls, 20) ?? false,
                };
            }
            finally
            {
                Com.Release(controls);
            }
        }
        finally
        {
            Com.Release(info);
        }
    }

    private NowPlaying WithTimeline(NowPlaying playing)
    {
        var timeline = Com.GetObject(session, SessionGetTimeline);
        if (timeline == 0) return playing;
        try
        {
            // TimelineProperties: 6 StartTime · 7 EndTime · 10 Position(TimeSpan 틱) · 11 LastUpdatedTime(FILETIME)
            var start = Com.GetInt64(timeline, 6) ?? 0;
            var end = Com.GetInt64(timeline, 7) ?? 0;
            var position = Com.GetInt64(timeline, 10);
            var updated = Com.GetInt64(timeline, 11);
            if (end <= start) return playing with { CanSeek = false };
            DateTimeOffset? at = updated is > 0 ? DateTimeOffset.FromFileTime(updated.Value) : null;
            return playing with
            {
                Duration = TimeSpan.FromTicks(end - start),
                Position = position is { } value ? TimeSpan.FromTicks(Math.Max(0, value - start)) : null,
                PositionAt = at,
            };
        }
        catch (ArgumentOutOfRangeException)
        {
            return playing;
        }
        finally
        {
            Com.Release(timeline);
        }
    }

    /// <summary>앨범아트(최대 4MB). IRandomAccessStreamReference.OpenReadAsync → COM IStream으로 읽는다.</summary>
    private static byte[]? ReadThumbnail(nint properties)
    {
        var reference = Com.GetObject(properties, 15);
        if (reference == 0) return null;
        var stream = Com.Await(Com.GetObject(reference, 6), TimeSpan.FromSeconds(3));
        Com.Release(reference);
        if (stream == 0) return null;
        try
        {
            if (Native.CreateStreamOverRandomAccessStream(stream, Com.IID_IStream, out var comStream) != 0) return null;
            try
            {
                return Com.ReadStream(comStream, 4 * 1024 * 1024);
            }
            finally
            {
                Com.Release(comStream);
            }
        }
        finally
        {
            Com.Release(stream);
        }
    }

    public void Dispose()
    {
        if (disposed) return;
        disposed = true;
        thread.Post(() =>
        {
            DetachSession();
            if (managerToken is { } token) Com.RemoveHandler(manager, ManagerRemoveCurrentSessionChanged, token);
            Com.Release(managerHandler);
            Com.Release(manager);
            manager = 0;
            managerHandler = 0;
        });
        thread.Dispose();
    }
}

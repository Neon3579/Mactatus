namespace Mactatus.App.Interop;

/// <summary>
/// 기본 출력 기기(스피커·헤드폰)의 볼륨·음소거가 바뀔 때 알려 준다(Core Audio, 공식 COM API).
/// 기본 출력 기기가 바뀌면 새 기기에 다시 붙는다. 볼륨을 바꾸지는 않고 읽기만 한다.
/// 칸 번호: mmdeviceapi.h · endpointvolume.h에 선언된 순서(IUnknown 3칸 다음부터).
/// </summary>
internal sealed unsafe class AudioVolume : IDisposable
{
    private static readonly Guid CLSID_MMDeviceEnumerator = new("BCDE0395-E52F-467C-8E3D-C4579291692E");
    private static readonly Guid IID_IMMDeviceEnumerator = new("A95664D2-9614-4F35-A746-DE8DB63617E6");
    private static readonly Guid IID_IMMNotificationClient = new("7991EEC9-7E89-4D85-8390-6C703CEC60C0");
    private static readonly Guid IID_IAudioEndpointVolume = new("5CDF2C82-841E-4546-9722-0CF74078229A");
    private static readonly Guid IID_IAudioEndpointVolumeCallback = new("657804FA-D6AD-4496-8A60-352752AF4F89");

    // IMMDeviceEnumerator
    private const int GetDefaultAudioEndpoint = 4;
    private const int RegisterEndpointNotificationCallback = 6;
    private const int UnregisterEndpointNotificationCallback = 7;

    // IMMDevice
    private const int Activate = 3;

    // IAudioEndpointVolume
    private const int RegisterControlChangeNotify = 3;
    private const int UnregisterControlChangeNotify = 4;

    // IMMNotificationClient: 3 OnDeviceStateChanged · 4 OnDeviceAdded · 5 OnDeviceRemoved · 6 OnDefaultDeviceChanged · 7 OnPropertyValueChanged
    private const int NotificationClientSlots = 8;
    private const int OnDefaultDeviceChanged = 6;

    // EDataFlow · ERole
    private const int Render = 0;
    private const int Multimedia = 1;

    private readonly ComThread thread = new("Mactatus.Audio", ApartmentState.MTA,
        setup: () => Native.RoInitialize(Native.RO_INIT_MULTITHREADED),
        teardown: Native.RoUninitialize);

    private nint enumerator;
    private nint deviceClient;
    private nint endpoint;
    private nint volumeCallback;

    /// <summary>볼륨(0~1)·음소거가 바뀜. 오디오 쪽 스레드에서 온다.</summary>
    public event Action<float, bool>? Changed;

    public void Start() => thread.Post(() =>
    {
        if (enumerator != 0) return;
        if (Native.CoCreateInstance(CLSID_MMDeviceEnumerator, 0, Native.CLSCTX_ALL, IID_IMMDeviceEnumerator, out enumerator) != 0 || enumerator == 0)
        {
            Core.Log.Error("audio", "오디오 기기 목록을 열지 못했어요.");
            enumerator = 0;
            return;
        }
        deviceClient = ComEventHandler.Create(IID_IMMNotificationClient, (Action<nint, nint>)DefaultDeviceChanged, NotificationClientSlots, OnDefaultDeviceChanged);
        if (((delegate* unmanaged<nint, nint, int>)Com.Slot(enumerator, RegisterEndpointNotificationCallback))(enumerator, deviceClient) != 0)
        {
            Com.Release(deviceClient);
            deviceClient = 0;
        }
        Attach();
    });

    /// <summary>기본 출력 기기가 바뀜(재생 쪽 · 멀티미디어 역할만 본다).</summary>
    private void DefaultDeviceChanged(nint flow, nint role)
    {
        if ((int)flow == Render && (int)role == Multimedia) thread.Post(Attach);
    }

    private void Attach()
    {
        Detach();
        if (enumerator == 0) return;
        nint device = 0;
        if (((delegate* unmanaged<nint, int, int, nint*, int>)Com.Slot(enumerator, GetDefaultAudioEndpoint))(enumerator, Render, Multimedia, &device) != 0 || device == 0)
            return;
        nint volume = 0;
        var iid = IID_IAudioEndpointVolume;
        ((delegate* unmanaged<nint, Guid*, uint, nint, nint*, int>)Com.Slot(device, Activate))(device, &iid, Native.CLSCTX_ALL, 0, &volume);
        Com.Release(device);
        if (volume == 0) return;
        var callback = ComEventHandler.Create(IID_IAudioEndpointVolumeCallback, (Action<nint>)Notified);
        if (((delegate* unmanaged<nint, nint, int>)Com.Slot(volume, RegisterControlChangeNotify))(volume, callback) != 0)
        {
            Com.Release(callback);
            Com.Release(volume);
            return;
        }
        endpoint = volume;
        volumeCallback = callback;
    }

    private void Detach()
    {
        if (endpoint == 0) return;
        ((delegate* unmanaged<nint, nint, int>)Com.Slot(endpoint, UnregisterControlChangeNotify))(endpoint, volumeCallback);
        Com.Release(volumeCallback);
        Com.Release(endpoint);
        volumeCallback = 0;
        endpoint = 0;
    }

    /// <summary>AUDIO_VOLUME_NOTIFICATION_DATA: GUID(16) · 음소거 BOOL(4) · 전체 볼륨 float(4) · …</summary>
    private void Notified(nint data)
    {
        if (data == 0) return;
        var muted = *(int*)(data + 16) != 0;
        var level = *(float*)(data + 20);
        Changed?.Invoke(Math.Clamp(level, 0f, 1f), muted);
    }

    public void Dispose()
    {
        Changed = null;
        thread.Post(() =>
        {
            Detach();
            if (deviceClient != 0)
            {
                ((delegate* unmanaged<nint, nint, int>)Com.Slot(enumerator, UnregisterEndpointNotificationCallback))(enumerator, deviceClient);
                Com.Release(deviceClient);
                deviceClient = 0;
            }
            Com.Release(enumerator);
            enumerator = 0;
        });
        thread.Dispose();
    }
}

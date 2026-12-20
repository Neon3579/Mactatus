using System.Runtime.InteropServices;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Mactatus.App.Interop;

/// <summary>
/// 탐색기와 같은 이름·아이콘·미리보기(썸네일). 셸 확장이 느릴 수 있어서 화면 스레드가 아닌 전용 STA 스레드에서 읽고,
/// 결과는 고정(Freeze)된 그림이라 어느 스레드에서나 쓸 수 있다.
/// </summary>
internal static unsafe class ShellItems
{
    private static readonly Guid IID_IShellItem = new("43826D1E-E718-42EE-BC55-A1E261C37BFE");
    private static readonly Guid IID_IShellItemImageFactory = new("BCC18B79-BA16-442F-80C4-8A59C30C463B");

    // SIIGBF
    public const int ResizeToFit = 0x0;
    public const int BiggerSizeOk = 0x1;
    public const int IconOnly = 0x4;
    public const int ThumbnailOnly = 0x8;

    private static readonly Lazy<ComThread> Worker = new(() => new ComThread("Mactatus 셸 그림", ApartmentState.STA));

    /// <summary>시작 메뉴에 등록된 앱(AppUserModelID)의 셸 경로.</summary>
    public static string AppPath(string appUserModelId) => @"shell:AppsFolder\" + appUserModelId;

    /// <summary>탐색기에 보이는 이름. 찾지 못하면 null.</summary>
    public static Task<string?> DisplayNameAsync(string parsingName) => Worker.Value.Run(() => DisplayName(parsingName));

    /// <summary>
    /// 아이콘·미리보기 그림(<paramref name="size"/> 픽셀 정사각형 안). 찾지 못하면 null.
    /// <paramref name="flags"/>: <see cref="IconOnly"/>(앱 아이콘), <see cref="ResizeToFit"/>(그림이면 미리보기).
    /// </summary>
    public static Task<BitmapSource?> ImageAsync(string parsingName, int size, int flags) => Worker.Value.Run(() => Image(parsingName, size, flags));

    private static nint Create(string parsingName)
    {
        try
        {
            return Native.SHCreateItemFromParsingName(parsingName, 0, IID_IShellItem, out var item) == 0 ? item : 0;
        }
        catch (Exception error) when (error is ArgumentException or COMException)
        {
            return 0;
        }
    }

    private static string? DisplayName(string parsingName)
    {
        var item = Create(parsingName);
        if (item == 0) return null;
        try
        {
            // IShellItem::GetDisplayName(SIGDN_NORMALDISPLAY = 0, LPWSTR*) — 5번째 칸
            char* name = null;
            var hr = ((delegate* unmanaged<nint, int, char**, int>)(*(void***)item)[5])(item, 0, &name);
            if (hr != 0 || name is null) return null;
            try
            {
                return new string(name);
            }
            finally
            {
                Marshal.FreeCoTaskMem((nint)name);
            }
        }
        finally
        {
            Com.Release(item);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct SIZE
    {
        public int Width;
        public int Height;
    }

    private static BitmapSource? Image(string parsingName, int size, int flags)
    {
        var item = Create(parsingName);
        if (item == 0) return null;
        var factory = Com.QueryInterface(item, IID_IShellItemImageFactory);
        Com.Release(item);
        if (factory == 0) return null;
        nint bitmap = 0;
        try
        {
            // IShellItemImageFactory::GetImage(SIZE, SIIGBF, HBITMAP*) — 3번째 칸
            var hr = ((delegate* unmanaged<nint, SIZE, int, nint*, int>)(*(void***)factory)[3])(factory, new SIZE { Width = size, Height = size }, flags, &bitmap);
            return hr == 0 && bitmap != 0 ? ToBitmapSource(bitmap) : null;
        }
        finally
        {
            if (bitmap != 0) Native.DeleteObject(bitmap);
            Com.Release(factory);
        }
    }

    /// <summary>
    /// 32비트 DIB(알파가 미리 곱해진 BGRA)를 그대로 복사한다. Imaging.CreateBitmapSourceFromHBitmap은
    /// 알파를 버려서 아이콘 둘레가 검게 나온다.
    /// </summary>
    private static BitmapSource? ToBitmapSource(nint bitmap)
    {
        Native.DIBSECTION section;
        if (Native.GetObject(bitmap, sizeof(Native.DIBSECTION), &section) == 0) return null;
        if (section.bmBitsPixel != 32 || section.bmBits is null || section.bmWidth <= 0 || section.bmHeight <= 0) return null;
        var width = section.bmWidth;
        var height = section.bmHeight;
        var stride = section.bmWidthBytes;
        var pixels = new byte[stride * height];
        var bottomUp = section.dsBmih.biHeight > 0;
        var source = (byte*)section.bmBits;
        for (var row = 0; row < height; row++)
        {
            var from = bottomUp ? height - 1 - row : row;
            new ReadOnlySpan<byte>(source + (long)from * stride, stride).CopyTo(pixels.AsSpan(row * stride, stride));
        }
        var result = BitmapSource.Create(width, height, 96, 96, PixelFormats.Pbgra32, null, pixels, stride);
        result.Freeze();
        return result;
    }
}

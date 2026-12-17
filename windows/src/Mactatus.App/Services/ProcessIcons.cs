using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Mactatus.App.Interop;

namespace Mactatus.App.Services;

/// <summary>실행 파일의 작은 아이콘(탐색기와 같은 아이콘). UI 스레드에서만 쓴다.</summary>
internal static unsafe class ProcessIcons
{
    private static readonly Dictionary<string, ImageSource?> Cache = new(StringComparer.OrdinalIgnoreCase);

    public static ImageSource? Get(string? path)
    {
        if (string.IsNullOrEmpty(path)) return null;
        if (Cache.TryGetValue(path, out var known)) return known;
        ImageSource? image = null;
        var info = new Native.SHFILEINFOW();
        if (Native.SHGetFileInfo(path, 0, ref info, sizeof(Native.SHFILEINFOW), Native.SHGFI_ICON | Native.SHGFI_SMALLICON) != 0 && info.hIcon != 0)
        {
            try
            {
                var bitmap = Imaging.CreateBitmapSourceFromHIcon(info.hIcon, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
                bitmap.Freeze();
                image = bitmap;
            }
            catch (Exception error) when (error is COMException or ArgumentException or InvalidOperationException)
            {
                image = null;
            }
            finally
            {
                Native.DestroyIcon(info.hIcon);
            }
        }
        if (Cache.Count > 256) Cache.Clear();
        Cache[path] = image;
        return image;
    }
}

using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using Mactatus.App.Interop;
using Mactatus.App.Island;
using Mactatus.Core;

namespace Mactatus.App.Services;

/// <summary>파일 열기·폴더에서 보기·휴지통·끌어 나가기(파일 트레이·다운로드·스크린샷이 같이 쓴다).</summary>
internal static unsafe class FileActions
{
    /// <summary>알려진 폴더(다운로드·스크린샷)의 실제 위치. OneDrive 등으로 옮겨 둔 경우도 따른다. 없으면 null.</summary>
    public static string? KnownFolder(Guid id)
    {
        char* path = null;
        try
        {
            return Native.SHGetKnownFolderPath(id, 0, 0, out path) == 0 && path is not null ? new string(path) : null;
        }
        finally
        {
            if (path is not null) Marshal.FreeCoTaskMem((nint)path);
        }
    }

    public static void Open(string path) => Shell.Open(path);

    /// <summary>탐색기에서 그 파일을 선택한 채로 연다.</summary>
    public static void ShowInFolder(string path)
    {
        try
        {
            using var process = Process.Start(new ProcessStartInfo("explorer.exe") { ArgumentList = { "/select," + path }, UseShellExecute = false });
        }
        catch (Exception error) when (error is Win32Exception or InvalidOperationException)
        {
            Log.Error("files", $"폴더를 열지 못했어요: {error.GetType().Name}");
        }
    }

    /// <summary>"편집" 동작(그림이면 그림판·사진 앱). 없으면 그냥 연다.</summary>
    public static void Edit(string path)
    {
        try
        {
            using var process = Process.Start(new ProcessStartInfo(path) { Verb = "edit", UseShellExecute = true });
        }
        catch (Exception error) when (error is Win32Exception or InvalidOperationException)
        {
            Open(path);
        }
    }

    /// <summary>휴지통으로 보낸다(되돌릴 수 있다). 성공하면 true.</summary>
    public static bool Recycle(string path)
    {
        // 경로 목록은 NUL 두 개로 끝나야 한다
        var from = path + "\0\0";
        fixed (char* pointer = from)
        {
            var operation = new Native.SHFILEOPSTRUCTW
            {
                wFunc = Native.FO_DELETE,
                pFrom = pointer,
                fFlags = (ushort)(Native.FOF_ALLOWUNDO | Native.FOF_NOCONFIRMATION | Native.FOF_SILENT | Native.FOF_NOERRORUI),
            };
            var result = Native.SHFileOperation(ref operation);
            if (result != 0) Log.Error("files", $"휴지통으로 보내지 못했어요: 0x{result:X}");
            return result == 0 && operation.fAnyOperationsAborted == 0;
        }
    }

    /// <summary>
    /// 파일을 끌어 다른 앱·폴더에 놓게 한다. 원본이 옮겨지지 않게 복사·바로 가기만 허락한다.
    /// 끄는 동안 아일랜드가 접히지 않게 알린다.
    /// </summary>
    public static void DragOut(DependencyObject source, IReadOnlyList<string> paths, IIslandHost? host)
    {
        var existing = paths.Where(path => File.Exists(path) || Directory.Exists(path)).ToArray();
        if (existing.Length == 0) return;
        host?.DragOutStarted();
        try
        {
            var data = new DataObject(DataFormats.FileDrop, existing);
            DragDrop.DoDragDrop(source, data, DragDropEffects.Copy | DragDropEffects.Link);
        }
        catch (Exception error) when (error is COMException or InvalidOperationException)
        {
            Log.Error("files", $"끌어 놓기 실패: {error.GetType().Name}");
        }
        finally
        {
            host?.DragOutEnded();
        }
    }

    /// <summary>마우스를 누른 채 조금 움직이면 끌기로 본다(Windows 기준 거리).</summary>
    public static bool IsDragGesture(Point start, Point now) =>
        Math.Abs(now.X - start.X) >= SystemParameters.MinimumHorizontalDragDistance ||
        Math.Abs(now.Y - start.Y) >= SystemParameters.MinimumVerticalDragDistance;
}

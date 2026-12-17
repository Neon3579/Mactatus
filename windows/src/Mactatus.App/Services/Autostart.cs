using System.Diagnostics;
using Mactatus.Core;
using Microsoft.Win32;

namespace Mactatus.App.Services;

/// <summary>
/// Windows를 시작할 때 실행(현재 사용자 Run 레지스트리). 관리자 권한이 필요 없다.
/// 사용자가 작업 관리자나 설정 → 앱 → 시작 프로그램에서 끈 것(StartupApproved)은 읽기만 하고 바꾸지 않는다.
/// </summary>
internal static class Autostart
{
    private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string ApprovedKey = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    private const string ValueName = "Mactatus";

    public static bool IsEnabled
    {
        get
        {
            try
            {
                using var key = Registry.CurrentUser.OpenSubKey(RunKey);
                return key?.GetValue(ValueName) is string { Length: > 0 };
            }
            catch (Exception error) when (error is System.Security.SecurityException or UnauthorizedAccessException or IOException)
            {
                return false;
            }
        }
    }

    /// <summary>등록은 돼 있지만 사용자가 시작 프로그램 목록에서 꺼 둠(첫 바이트가 홀수면 꺼짐).</summary>
    public static bool IsBlockedByUser
    {
        get
        {
            try
            {
                using var key = Registry.CurrentUser.OpenSubKey(ApprovedKey);
                return key?.GetValue(ValueName) is byte[] { Length: > 0 } state && (state[0] & 1) == 1;
            }
            catch (Exception error) when (error is System.Security.SecurityException or UnauthorizedAccessException or IOException)
            {
                return false;
            }
        }
    }

    /// <summary>켜거나 끈다. 실패하면 false.</summary>
    public static bool Set(bool enabled)
    {
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(RunKey, writable: true);
            if (enabled)
            {
                if (Environment.ProcessPath is not { } path) return false;
                key.SetValue(ValueName, $"\"{path}\"", RegistryValueKind.String);
            }
            else
            {
                key.DeleteValue(ValueName, throwOnMissingValue: false);
            }
            return true;
        }
        catch (Exception error) when (error is System.Security.SecurityException or UnauthorizedAccessException or IOException)
        {
            Log.Error("autostart", $"시작 프로그램 등록 실패: {error.GetType().Name}");
            return false;
        }
    }

    /// <summary>설정 → 앱 → 시작 프로그램 화면을 연다.</summary>
    public static void OpenStartupSettings() => Shell.Open("ms-settings:startupapps");
}

/// <summary>다른 프로그램·설정 화면 열기.</summary>
internal static class Shell
{
    public static void Open(string target)
    {
        try
        {
            using var process = Process.Start(new ProcessStartInfo(target) { UseShellExecute = true });
        }
        catch (Exception error) when (error is System.ComponentModel.Win32Exception or InvalidOperationException or FileNotFoundException)
        {
            Log.Error("shell", $"열지 못했어요: {target} ({error.GetType().Name})");
        }
    }
}

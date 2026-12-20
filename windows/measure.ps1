# Read-only, process-wide sampling. No elevation, window activation or settings changes.
param(
    [ValidateRange(1, 3600)][int]$Seconds = 60,
    [int]$ProcessId,
    [switch]$CheckIsland
)

$ErrorActionPreference = 'Stop'
$app = @(Get-Process -Name Mactatus | Where-Object { !$ProcessId -or $_.Id -eq $ProcessId })
if ($app.Count -ne 1) { throw 'Select one running Mactatus instance with -ProcessId.' }
$app = $app[0]

if ($CheckIsland -and !('MactatusMeasure' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class MactatusMeasure {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect bounds);
    struct Rect { public int left, top, right, bottom; }
    public static int Height(int pid) {
        IntPtr hwnd = FindWindow("Mactatus.Island", null);
        int owner;
        Rect rect;
        GetWindowThreadProcessId(hwnd, out owner);
        if (owner != pid || !IsWindowVisible(hwnd) || !GetWindowRect(hwnd, out rect)) return 0;
        return rect.bottom - rect.top;
    }
}
'@
}

if ($CheckIsland) {
    $height = [MactatusMeasure]::Height($app.Id)
    if (!$height) { throw 'Island is hidden or unavailable.' }
}
$app.Refresh()
$cpu = $app.TotalProcessorTime
$clock = [Diagnostics.Stopwatch]::StartNew()
$samples = foreach ($i in 1..$Seconds) {
    Start-Sleep -Seconds 1
    $app.Refresh()
    if ($app.HasExited) { throw 'Mactatus exited during measurement.' }
    if ($CheckIsland -and [Math]::Abs([MactatusMeasure]::Height($app.Id) - $height) -gt 2) {
        throw 'Island height changed. Repeat with a stable view.'
    }
    [pscustomobject]@{ WorkingSet = $app.WorkingSet64 / 1MB; Private = $app.PrivateMemorySize64 / 1MB }
}
$cpuSeconds = ($app.TotalProcessorTime - $cpu).TotalSeconds
$clock.Stop()
$ws = $samples | Measure-Object WorkingSet -Average -Maximum
$private = $samples | Measure-Object Private -Average -Maximum
[pscustomobject]@{
    ProcessId = $app.Id
    Seconds = [Math]::Round($clock.Elapsed.TotalSeconds, 2)
    CpuOneCorePercent = [Math]::Round(100 * $cpuSeconds / $clock.Elapsed.TotalSeconds, 3)
    WorkingSetMeanMiB = [Math]::Round($ws.Average, 2)
    WorkingSetMaxMiB = [Math]::Round($ws.Maximum, 2)
    PrivateBytesMeanMiB = [Math]::Round($private.Average, 2)
    PrivateBytesMaxMiB = [Math]::Round($private.Maximum, 2)
}

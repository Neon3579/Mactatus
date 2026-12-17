# Runs the built app on a Windows desktop and records what happened. Used by
# .github/workflows/windows.yml; also works by hand after build.cmd (pwsh or Windows PowerShell 5.1).
# ASCII only: Windows PowerShell 5.1 reads BOM-less scripts with the ANSI code page.
#
# 1. --snapshot: PNGs of every window (light and dark) and summary.txt
# 2. Tray mode: where the icons are, a second copy opens the usage window, a click outside closes it,
#    clicks on the icons (real mouse clicks when the icon is on the taskbar, otherwise the message the
#    shell would send), Esc, the right-click menu. After each step: screenshot and the app's visible windows
# 3. CPU and memory for 60 s: idle (windows closed), system window open, --metrics-detail
# 4. Polite shutdown with taskkill (WM_CLOSE), as run.cmd does
# 5. --snapshot again with high contrast on (turned off again afterwards)
# 6. Crash reports the app left in the Windows event log
# Results go to -Out; report.txt is the summary. Exit code 1 if a step failed.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\build\Mactatus\Mactatus.exe'),
    [string]$Out = (Join-Path ([IO.Path]::GetTempPath()) 'mactatus-ci'),
    [int]$MeasureSeconds = 60,
    [switch]$SkipHighContrast
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$reportPath = Join-Path $Out 'report.txt'
Set-Content -Path $reportPath -Value 'Mactatus Windows check' -Encoding utf8
$script:failed = $false
$started = Get-Date

function Note([string]$text) {
    Write-Host $text
    Add-Content -Path $reportPath -Value $text -Encoding utf8
}

function Fail([string]$text) {
    $script:failed = $true
    Note "FAILED: $text"
}

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class MactatusCheck
{
    public delegate bool EnumProc(IntPtr hwnd, IntPtr data);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    public struct NOTIFYICONIDENTIFIER { public int cbSize; public IntPtr hWnd; public int uID; public Guid guidItem; }

    [StructLayout(LayoutKind.Sequential)]
    public struct HIGHCONTRAST { public int cbSize; public int dwFlags; public IntPtr lpszDefaultScheme; }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string className, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, int message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr data);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int length);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder text, int length);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(int flags, int dx, int dy, int data, IntPtr extra);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, int flags, IntPtr extra);
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref NOTIFYICONIDENTIFIER identifier, out RECT rect);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SystemParametersInfo(int action, int size, ref HIGHCONTRAST value, int flags);

    public static List<string> VisibleWindows(int pid)
    {
        var result = new List<string>();
        var foreground = GetForegroundWindow();
        EnumWindows((hwnd, data) =>
        {
            int owner;
            GetWindowThreadProcessId(hwnd, out owner);
            if (owner == pid && IsWindowVisible(hwnd))
            {
                var title = new StringBuilder(256);
                GetWindowText(hwnd, title, title.Capacity);
                var type = new StringBuilder(256);
                GetClassName(hwnd, type, type.Capacity);
                RECT r;
                GetWindowRect(hwnd, out r);
                result.Add(string.Format("'{0}' ({1}) at {2},{3} size {4}x{5}{6}", title, type, r.Left, r.Top,
                    r.Right - r.Left, r.Bottom - r.Top, hwnd == foreground ? ", foreground" : ""));
            }
            return true;
        }, IntPtr.Zero);
        return result;
    }

    public static string ForegroundOwner()
    {
        var hwnd = GetForegroundWindow();
        if (hwnd == IntPtr.Zero) return "none";
        int pid;
        GetWindowThreadProcessId(hwnd, out pid);
        var title = new StringBuilder(256);
        GetWindowText(hwnd, title, title.Capacity);
        return string.Format("'{0}' of process {1}", title, pid);
    }

    // HRESULT of Shell_NotifyIconGetRect (0 = found)
    public static int IconRect(IntPtr hwnd, int id, out RECT rect)
    {
        var identifier = new NOTIFYICONIDENTIFIER { cbSize = Marshal.SizeOf(typeof(NOTIFYICONIDENTIFIER)), hWnd = hwnd, uID = id };
        return Shell_NotifyIconGetRect(ref identifier, out rect);
    }

    public static void Click(int x, int y, bool right)
    {
        SetCursorPos(x, y);
        Thread.Sleep(150);
        mouse_event(right ? 0x0008 : 0x0002, 0, 0, 0, IntPtr.Zero);
        Thread.Sleep(60);
        mouse_event(right ? 0x0010 : 0x0004, 0, 0, 0, IntPtr.Zero);
    }

    public static void Key(byte key)
    {
        keybd_event(key, 0, 0, IntPtr.Zero);
        Thread.Sleep(60);
        keybd_event(key, 0, 2, IntPtr.Zero);
    }

    public static string SetHighContrast(bool on)
    {
        var value = new HIGHCONTRAST { cbSize = Marshal.SizeOf(typeof(HIGHCONTRAST)) };
        if (!SystemParametersInfo(0x0042, value.cbSize, ref value, 0)) return "reading failed, error " + Marshal.GetLastWin32Error();
        var scheme = value.lpszDefaultScheme == IntPtr.Zero ? null : Marshal.PtrToStringUni(value.lpszDefaultScheme);
        var allocated = IntPtr.Zero;
        if (string.IsNullOrEmpty(scheme))
        {
            scheme = "High Contrast Black";
            allocated = Marshal.StringToHGlobalUni(scheme);
            value.lpszDefaultScheme = allocated;
        }
        value.dwFlags = on ? (value.dwFlags | 1) : (value.dwFlags & ~1);
        var changed = SystemParametersInfo(0x0043, value.cbSize, ref value, 3);
        var error = Marshal.GetLastWin32Error();
        if (allocated != IntPtr.Zero) Marshal.FreeHGlobal(allocated);
        var check = new HIGHCONTRAST { cbSize = value.cbSize };
        SystemParametersInfo(0x0042, check.cbSize, ref check, 0);
        return string.Format("turning {0}: {1}{2}, scheme '{3}', now on: {4}", on ? "on" : "off",
            changed ? "done" : "failed", changed ? "" : " (error " + error + ")", scheme, (check.dwFlags & 1) != 0);
    }
}
'@

$primary = [System.Windows.Forms.Screen]::PrimaryScreen

function Start-App([string[]]$Arguments = @()) {
    $info = New-Object System.Diagnostics.ProcessStartInfo $Exe
    $info.Arguments = ($Arguments | ForEach-Object { '"' + $_ + '"' }) -join ' '
    $info.UseShellExecute = $false
    $info.WorkingDirectory = $Out
    return [System.Diagnostics.Process]::Start($info)
}

function Wait-Exit([System.Diagnostics.Process]$Process, [string]$Label, [int]$Seconds) {
    if ($Process.WaitForExit($Seconds * 1000)) {
        Note "${Label}: exit code $($Process.ExitCode)"
        if ($Process.ExitCode -ne 0) { Fail "${Label}: exit code $($Process.ExitCode)" }
    } else {
        $Process.Kill()
        Fail "${Label}: did not finish in $Seconds s"
    }
}

function Save-Screen([string]$Name) {
    try {
        $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
        $bitmap = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
        $bitmap.Save((Join-Path $Out $Name), [System.Drawing.Imaging.ImageFormat]::Png)
        $graphics.Dispose()
        $bitmap.Dispose()
        Note "  screenshot: $Name"
    } catch {
        Note "  screenshot $Name failed: $($_.Exception.Message)"
    }
}

function Show-Windows([System.Diagnostics.Process]$Process) {
    $windows = [MactatusCheck]::VisibleWindows($Process.Id)
    if ($windows.Count -eq 0) { Note '  visible windows: none' }
    foreach ($window in $windows) { Note "  visible window: $window" }
    Note "  foreground: $([MactatusCheck]::ForegroundOwner())"
}

function After([System.Diagnostics.Process]$Process, [string]$Label, [string]$Screenshot) {
    Start-Sleep -Seconds 3
    Note "after ${Label}:"
    Show-Windows $Process
    if ($Screenshot) { Save-Screen $Screenshot }
}

function Test-OnTaskbar($Rect) {
    if ($null -eq $Rect) { return $false }
    $point = New-Object System.Drawing.Point ([int](($Rect.Left + $Rect.Right) / 2)), ([int](($Rect.Top + $Rect.Bottom) / 2))
    return $primary.Bounds.Contains($point) -and -not $primary.WorkingArea.Contains($point)
}

function Get-IconRect([IntPtr]$Window, [int]$Id, [string]$Label) {
    $rect = New-Object MactatusCheck+RECT
    $result = [MactatusCheck]::IconRect($Window, $Id, [ref]$rect)
    if ($result -ne 0) {
        Note ('{0} icon: not found (0x{1:X8})' -f $Label, $result)
        return $null
    }
    $where = if (Test-OnTaskbar $rect) { 'on the taskbar' } else { 'not on the taskbar (hidden icons?)' }
    Note ('{0} icon: {1},{2} size {3}x{4}, {5}' -f $Label, $rect.Left, $rect.Top, ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top), $where)
    return $rect
}

# A real click on the icon when it is on the taskbar; otherwise the message the shell would send
# (NOTIFYICON_VERSION_4: WM_APP + 2, wParam = x and y, lParam = event and icon id)
function Invoke-Icon([IntPtr]$Window, [int]$Id, $Rect, [bool]$Right) {
    if (Test-OnTaskbar $Rect) {
        [MactatusCheck]::Click([int](($Rect.Left + $Rect.Right) / 2), [int](($Rect.Top + $Rect.Bottom) / 2), $Right)
        return 'real mouse click'
    }
    $x = $primary.Bounds.Right - 40
    $y = $primary.Bounds.Bottom - 20
    $message = if ($Right) { 0x007B } else { 0x0400 }
    [void][MactatusCheck]::PostMessage($Window, 0x8002, [IntPtr](($x -band 0xFFFF) -bor ($y -shl 16)), [IntPtr]($message -bor ($Id -shl 16)))
    return 'posted the shell message'
}

function Measure-App([System.Diagnostics.Process]$Process, [string]$Label) {
    $Process.Refresh()
    $before = $Process.TotalProcessorTime
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $MeasureSeconds
    $Process.Refresh()
    if ($Process.HasExited) {
        Fail "${Label}: the app exited during the measurement (exit code $($Process.ExitCode))"
        return
    }
    $oneCore = ($Process.TotalProcessorTime - $before).TotalSeconds / $clock.Elapsed.TotalSeconds * 100
    $cores = [Environment]::ProcessorCount
    Note ('{0}: CPU {1:N2}% of one core ({2:N3}% of all {3} cores), working set {4:N0} MB, private {5:N0} MB' -f
        $Label, $oneCore, ($oneCore / $cores), $cores, ($Process.WorkingSet64 / 1MB), ($Process.PrivateMemorySize64 / 1MB))
}

function Stop-Politely([System.Diagnostics.Process]$Process, [string]$Label) {
    # Windows PowerShell 5.1 would stop the script on taskkill's error text otherwise
    $ErrorActionPreference = 'Continue'
    $output = & taskkill.exe /pid $Process.Id 2>&1
    Note "${Label}: taskkill exit code $LASTEXITCODE ($(($output | Out-String).Trim()))"
    Wait-Exit $Process $Label 15
}

# Runs a script block on another thread and gives up after a while (changing system settings can hang)
function Invoke-WithTimeout([scriptblock]$Action, [int]$Seconds) {
    $shell = [PowerShell]::Create()
    [void]$shell.AddScript($Action.ToString())
    $handle = $shell.BeginInvoke()
    if (-not $handle.AsyncWaitHandle.WaitOne($Seconds * 1000)) { return "timed out after $Seconds s" }
    $output = $shell.EndInvoke($handle)
    if ($shell.Streams.Error.Count -gt 0) { return "error: $($shell.Streams.Error[0])" }
    return ($output -join ' ')
}

# Environment
try {
    $os = Get-CimInstance Win32_OperatingSystem
    Note "OS: $($os.Caption) $($os.Version) (build $($os.BuildNumber)), culture $((Get-Culture).Name), UI $((Get-UICulture).Name)"
    Note ('Session {0}, interactive {1}, explorer running {2}' -f [System.Diagnostics.Process]::GetCurrentProcess().SessionId,
        [Environment]::UserInteractive, [bool](Get-Process explorer -ErrorAction SilentlyContinue))
    Note "Primary screen: bounds $($primary.Bounds), work area $($primary.WorkingArea)"
    $fonts = Join-Path $env:WINDIR 'Fonts'
    Note ('Fonts: Segoe UI Variable {0}, Segoe Fluent Icons {1}, Segoe MDL2 Assets {2}, Malgun Gothic {3}' -f
        (Test-Path (Join-Path $fonts 'SegUIVar.ttf')), (Test-Path (Join-Path $fonts 'SegoeIcons.ttf')),
        (Test-Path (Join-Path $fonts 'segmdl2.ttf')), (Test-Path (Join-Path $fonts 'malgun.ttf')))
    $theme = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -ErrorAction SilentlyContinue
    Note "Theme: apps light $($theme.AppsUseLightTheme), system light $($theme.SystemUsesLightTheme), transparency $($theme.EnableTransparency)"
    Note "Display adapters: $((Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }) -join ', ')"
} catch {
    Note "environment info failed: $($_.Exception.Message)"
}

# 1. Snapshot
Note ''
Note '== --snapshot'
try {
    $snapshotFolder = Join-Path $Out 'snapshots'
    Wait-Exit (Start-App @('--snapshot', $snapshotFolder)) 'snapshot' 180
    Get-ChildItem $snapshotFolder -ErrorAction SilentlyContinue | ForEach-Object { Note "  $($_.Name) $($_.Length) bytes" }
} catch {
    Fail "snapshot: $($_.Exception.Message)"
}

# 2. Tray mode
Note ''
Note '== Tray mode'
$app = $null
try {
    $app = Start-App
    Start-Sleep -Seconds 12
    if ($app.HasExited) { throw "the app exited at start (exit code $($app.ExitCode))" }
    $messages = [MactatusCheck]::FindWindow($null, 'Mactatus.MessageWindow')
    Note "message window found: $($messages -ne [IntPtr]::Zero)"
    $usageIcon = Get-IconRect $messages 1 'usage'
    $systemIcon = Get-IconRect $messages 2 'system'
    Show-Windows $app
    Save-Screen 'tray-1-started.png'
    Measure-App $app 'idle, windows closed'

    # A second copy asks the running one to open the usage window, then exits
    Wait-Exit (Start-App) 'second copy' 30
    After $app 'the second copy' 'tray-2-second-copy.png'

    $area = $primary.WorkingArea
    [MactatusCheck]::Click([int]($area.Left + $area.Width / 2), [int]($area.Top + $area.Height / 2), $false)
    After $app 'a click in the middle of the screen (should close the window)' ''

    $how = Invoke-Icon $messages 1 $usageIcon $false
    After $app "a click on the usage icon ($how)" 'tray-3-usage-icon.png'

    [MactatusCheck]::Key(0x1B)
    After $app 'Esc (should close the window)' ''

    $how = Invoke-Icon $messages 2 $systemIcon $false
    After $app "a click on the system icon ($how)" 'tray-4-system-icon.png'
    Measure-App $app 'system window open (measures every second)'
    After $app 'the measurement' 'tray-5-system-after-a-minute.png'

    $how = Invoke-Icon $messages 1 $usageIcon $true
    After $app "a right click on the usage icon ($how)" 'tray-6-menu.png'
    [MactatusCheck]::Key(0x1B)
    After $app 'Esc (should close the menu)' ''

    Stop-Politely $app 'tray mode'
} catch {
    Fail "tray mode: $($_.Exception.Message)"
    if ($app -and -not $app.HasExited) { $app.Kill() }
}

# 3. --metrics-detail (measures every second with no window open)
Note ''
Note '== --metrics-detail'
$detail = $null
try {
    $detail = Start-App @('--metrics-detail')
    Start-Sleep -Seconds 12
    if ($detail.HasExited) { throw "the app exited at start (exit code $($detail.ExitCode))" }
    Measure-App $detail 'metrics-detail'
    Stop-Politely $detail 'metrics-detail'
} catch {
    Fail "metrics-detail: $($_.Exception.Message)"
    if ($detail -and -not $detail.HasExited) { $detail.Kill() }
}

# 5. High contrast
if (-not $SkipHighContrast) {
    Note ''
    Note '== --snapshot with high contrast'
    try {
        Note "high contrast $(Invoke-WithTimeout { [MactatusCheck]::SetHighContrast($true) } 60)"
        Start-Sleep -Seconds 5
        $contrastFolder = Join-Path $Out 'snapshots-high-contrast'
        Wait-Exit (Start-App @('--snapshot', $contrastFolder)) 'high contrast snapshot' 180
        Get-ChildItem $contrastFolder -ErrorAction SilentlyContinue | ForEach-Object { Note "  $($_.Name) $($_.Length) bytes" }
    } catch {
        Fail "high contrast snapshot: $($_.Exception.Message)"
    } finally {
        Note "high contrast $(Invoke-WithTimeout { [MactatusCheck]::SetHighContrast($false) } 60)"
    }
}

# 6. Crash reports
Note ''
Note '== Event log (Application: .NET Runtime, Application Error) since the start'
try {
    $events = Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = '.NET Runtime', 'Application Error'; StartTime = $started } -ErrorAction SilentlyContinue |
        Where-Object { $_.Message -match 'Mactatus' }
    if (-not $events) { Note 'none' }
    foreach ($entry in $events) { Note "$($entry.TimeCreated) $($entry.ProviderName) $($entry.Id)"; Note $entry.Message }
} catch {
    Note "reading the event log failed: $($_.Exception.Message)"
}

Note ''
Note $(if ($script:failed) { 'Result: something failed (see FAILED lines)' } else { 'Result: every step ran' })
if ($script:failed) { exit 1 }

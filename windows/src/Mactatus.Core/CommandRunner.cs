using System.Diagnostics;
using System.Text;
using System.Text.RegularExpressions;

namespace Mactatus.Core;

public sealed record CommandResult(int ExitCode, byte[] Stdout, bool TimedOut)
{
    public string StdoutText => Encoding.UTF8.GetString(Stdout);
}

/// <summary>외부 명령(claude, codex 등)을 창 없이 실행한다.</summary>
public static partial class CommandRunner
{
    /// <summary>표준 출력만 모으고(표준 오류는 버림), 시간이 지나면 자식 프로세스까지 끝낸다.</summary>
    public static async Task<CommandResult> RunAsync(
        string executable,
        IReadOnlyList<string> arguments,
        TimeSpan timeout,
        string? workingDirectory = null,
        CancellationToken cancellation = default)
    {
        var start = StartInfo(executable, arguments);
        start.RedirectStandardOutput = true;
        start.RedirectStandardError = true;
        start.RedirectStandardInput = true;
        start.StandardOutputEncoding = Encoding.UTF8;
        if (workingDirectory is not null) start.WorkingDirectory = workingDirectory;

        using var process = new Process { StartInfo = start };
        try
        {
            process.Start();
        }
        catch (Exception error) when (error is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            return new CommandResult(-1, [], TimedOut: false);
        }
        process.StandardInput.Close();
        var output = new PipeCollector();
        var reading = output.ReadAllAsync(process.StandardOutput.BaseStream);
        var draining = new PipeCollector(keep: false).ReadAllAsync(process.StandardError.BaseStream);

        using var limit = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        limit.CancelAfter(timeout);
        var timedOut = false;
        try
        {
            await process.WaitForExitAsync(limit.Token).ConfigureAwait(false);
        }
        catch (OperationCanceledException)
        {
            Kill(process);
            cancellation.ThrowIfCancellationRequested();
            timedOut = true;
        }
        // 손자 프로세스가 출력 파이프를 붙잡고 있으면 끝까지 기다리지 않는다
        var pipes = Task.WhenAll(reading, draining);
        if (await Task.WhenAny(pipes, Task.Delay(TimeSpan.FromSeconds(timedOut ? 2 : 5), CancellationToken.None)).ConfigureAwait(false) != pipes)
        {
            Kill(process);
        }
        var exitCode = process.HasExited ? process.ExitCode : -1;
        return new CommandResult(exitCode, output.Snapshot(), timedOut);
    }

    /// <summary>파이프 내용을 모은다(읽는 중에도 안전하게 꺼낼 수 있게 잠금을 쓴다).</summary>
    internal sealed class PipeCollector(bool keep = true)
    {
        private readonly List<byte> buffer = [];
        private readonly Lock gate = new();

        public async Task ReadAllAsync(Stream stream)
        {
            var chunk = new byte[16 * 1024];
            try
            {
                int count;
                while ((count = await stream.ReadAsync(chunk).ConfigureAwait(false)) > 0)
                {
                    if (!keep) continue;
                    lock (gate) buffer.AddRange(chunk.AsSpan(0, count));
                }
            }
            catch (Exception error) when (error is IOException or ObjectDisposedException or InvalidOperationException)
            {
                // 프로세스를 끝내면 파이프가 닫히며 여기로 온다
            }
        }

        public byte[] Snapshot()
        {
            lock (gate) return buffer.ToArray();
        }
    }

    /// <summary>
    /// 실행 정보. Windows에서 .cmd·.bat(npm으로 깐 명령)은 cmd.exe로 실행한다.
    /// 인자는 따옴표·%·! 없이 단순한 것만 받는다(cmd가 다르게 해석할 여지를 없앰).
    /// </summary>
    public static ProcessStartInfo StartInfo(string executable, IReadOnlyList<string> arguments)
    {
        ProcessStartInfo start;
        if (OperatingSystem.IsWindows() && IsBatchFile(executable))
        {
            var shell = Environment.GetEnvironmentVariable("ComSpec") is { Length: > 0 } comSpec ? comSpec : "cmd.exe";
            var line = new StringBuilder("/d /s /c \"\"").Append(executable).Append('"');
            foreach (var argument in arguments) line.Append(' ').Append(QuoteForCmd(argument));
            line.Append('"');
            start = new ProcessStartInfo(shell) { Arguments = line.ToString() };
        }
        else
        {
            start = new ProcessStartInfo(executable);
            foreach (var argument in arguments) start.ArgumentList.Add(argument);
        }
        start.UseShellExecute = false;
        start.CreateNoWindow = true;
        return start;
    }

    public static bool IsBatchFile(string path) =>
        path.EndsWith(".cmd", StringComparison.OrdinalIgnoreCase) || path.EndsWith(".bat", StringComparison.OrdinalIgnoreCase);

    internal static string QuoteForCmd(string argument)
    {
        if (argument.Length > 0 && SimpleArgument().IsMatch(argument)) return argument;
        if (argument.IndexOfAny(['"', '%', '!', '\r', '\n']) >= 0)
            throw new ArgumentException("cmd로 넘길 수 없는 인자예요.", nameof(argument));
        return $"\"{argument}\"";
    }

    public static void Kill(Process process)
    {
        try
        {
            if (!process.HasExited) process.Kill(entireProcessTree: true);
        }
        catch (Exception error) when (error is InvalidOperationException or System.ComponentModel.Win32Exception or NotSupportedException)
        {
            // 이미 끝났거나 권한이 없으면 그냥 둔다
        }
    }

    /// <summary>
    /// PATH(이 프로세스 + 사용자·시스템 설정의 최신 값)와 추가 폴더에서 명령을 찾는다.
    /// Windows에서는 PATHEXT 확장자(.exe, .cmd …)가 붙은 파일만 본다(npm이 함께 두는 확장자 없는 sh 스크립트 제외).
    /// </summary>
    public static string? FindExecutable(string name, IEnumerable<string>? extraDirectories = null)
    {
        var directories = SearchDirectories().Concat(extraDirectories ?? []).Distinct(StringComparer.OrdinalIgnoreCase);
        var extensions = OperatingSystem.IsWindows() ? WindowsExtensions() : [""];
        foreach (var directory in directories)
        {
            foreach (var extension in extensions)
            {
                string candidate;
                try
                {
                    candidate = Path.Combine(directory, name + extension);
                }
                catch (ArgumentException)
                {
                    continue;
                }
                if (File.Exists(candidate)) return candidate;
            }
        }
        return null;
    }

    private static IEnumerable<string> SearchDirectories()
    {
        var values = new List<string?> { Environment.GetEnvironmentVariable("PATH") };
        if (OperatingSystem.IsWindows())
        {
            // 로그인한 뒤 설치한 명령도 찾도록 레지스트리에 저장된 값도 본다
            values.Add(Environment.GetEnvironmentVariable("PATH", EnvironmentVariableTarget.User));
            values.Add(Environment.GetEnvironmentVariable("PATH", EnvironmentVariableTarget.Machine));
        }
        foreach (var value in values)
        {
            if (string.IsNullOrEmpty(value)) continue;
            foreach (var part in value.Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            {
                var expanded = Environment.ExpandEnvironmentVariables(part.Trim('"'));
                if (expanded.Length > 0) yield return expanded;
            }
        }
    }

    private static string[] WindowsExtensions()
    {
        var pathExt = Environment.GetEnvironmentVariable("PATHEXT");
        var known = string.IsNullOrEmpty(pathExt)
            ? [".COM", ".EXE", ".BAT", ".CMD"]
            : pathExt.Split(';', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        // 스크립트 호스트용 확장자(.VBS, .JS …)는 실행하지 않는다
        return known.Where(ext => ext.ToUpperInvariant() is ".EXE" or ".CMD" or ".BAT" or ".COM").ToArray();
    }

    [GeneratedRegex(@"^[A-Za-z0-9_\-./:=,@+\\]+$")]
    private static partial Regex SimpleArgument();
}

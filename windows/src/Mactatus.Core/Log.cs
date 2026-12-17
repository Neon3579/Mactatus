using System.Diagnostics;
using System.Text;

namespace Mactatus.Core;

/// <summary>
/// 디버그 출력(DebugView·Visual Studio 출력 창)으로 남기는 기록. 실행할 때 <c>--log &lt;파일&gt;</c>을 주면
/// 그 파일에도 덧붙인다(문제를 찾을 때와 CI 확인용. 주지 않으면 파일로 쓰지 않는다).
/// 토큰·이메일 같은 값은 넣지 않는다.
/// </summary>
public static class Log
{
    private static readonly Lock gate = new();
    private static StreamWriter? file;

    public static void Info(string area, string message) => Write(area, message, error: false);

    public static void Error(string area, string message) => Write(area, message, error: true);

    /// <summary>
    /// 기록을 이 파일에도 덧붙인다. 줄마다 시각, INFO 또는 ERROR, 영역이 앞에 붙는다(CI가 ASCII로 찾을 수 있게).
    /// 돌려받은 것을 Dispose하면 그만 쓴다.
    /// </summary>
    public static IDisposable ToFile(string path)
    {
        // 다른 프로그램이 쓰는 중에도 읽을 수 있게
        var stream = new FileStream(path, FileMode.Append, FileAccess.Write, FileShare.ReadWrite);
        var writer = new StreamWriter(stream, new UTF8Encoding(false)) { AutoFlush = true };
        lock (gate)
        {
            file?.Dispose();
            file = writer;
        }
        return new FileHandle(writer);
    }

    private static void Write(string area, string message, bool error)
    {
        Trace.WriteLine(error ? $"[Mactatus/{area}] 오류: {message}" : $"[Mactatus/{area}] {message}");
        lock (gate)
        {
            if (file is null) return;
            try
            {
                file.WriteLine($"{DateTime.Now:HH:mm:ss.fff} {(error ? "ERROR" : "INFO ")} {area}: {message}");
            }
            catch (Exception failure) when (failure is IOException or ObjectDisposedException)
            {
                // 디스크가 가득 찼거나 하면 파일 기록만 멈춘다
                file = null;
            }
        }
    }

    private sealed class FileHandle(StreamWriter writer) : IDisposable
    {
        public void Dispose()
        {
            lock (gate)
            {
                if (file == writer) file = null;
            }
            writer.Dispose();
        }
    }
}

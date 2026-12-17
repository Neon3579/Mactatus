using System.Diagnostics;

namespace Mactatus.Core;

/// <summary>
/// 디버그 출력(DebugView·Visual Studio 출력 창)으로만 남기는 기록. 파일로 쓰지 않는다.
/// 토큰·이메일 같은 값은 넣지 않는다.
/// </summary>
public static class Log
{
    public static void Info(string area, string message) => Trace.WriteLine($"[Mactatus/{area}] {message}");

    public static void Error(string area, string message) => Trace.WriteLine($"[Mactatus/{area}] 오류: {message}");
}

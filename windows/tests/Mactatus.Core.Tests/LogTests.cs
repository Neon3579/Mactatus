namespace Mactatus.Core.Tests;

internal static class LogTests
{
    [Test]
    public static void WritesToFileOnlyWhileOpen()
    {
        var folder = Path.Combine(Path.GetTempPath(), $"mactatus-log-{Guid.NewGuid():N}");
        Directory.CreateDirectory(folder);
        try
        {
            var path = Path.Combine(folder, "app.log");
            Log.Info("test", "파일을 열기 전");
            using (Log.ToFile(path))
            {
                Log.Info("test", "시작");
                Log.Error("metrics", "측정 실패: OverflowException");
                // 쓰는 중에도 읽을 수 있다
                using var reader = new StreamReader(new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite));
                Check.True(reader.ReadToEnd().Contains("시작"), "쓰는 중에 읽기");
            }
            Log.Info("test", "닫은 뒤");

            var lines = File.ReadAllLines(path);
            Check.Equal(2, lines.Length, "줄 수");
            Check.True(lines[0].EndsWith(" INFO  test: 시작", StringComparison.Ordinal), $"첫 줄 '{lines[0]}'");
            Check.True(lines[1].EndsWith(" ERROR metrics: 측정 실패: OverflowException", StringComparison.Ordinal), $"둘째 줄 '{lines[1]}'");
            // 맨 앞은 시각(HH:mm:ss.fff)
            Check.True(TimeOnly.TryParseExact(lines[0][..12], "HH:mm:ss.fff", out _), "시각");

            // 다시 열면 덧붙인다
            using (Log.ToFile(path)) Log.Info("test", "다시");
            Check.Equal(3, File.ReadAllLines(path).Length, "덧붙인 뒤 줄 수");
        }
        finally
        {
            Directory.Delete(folder, recursive: true);
        }
    }
}

namespace Mactatus.Core;

/// <summary>사용자 폴더 위치. 다른 앱의 폴더(~/.claude, ~/.codex, ~/.gemini)는 읽기만 한다.</summary>
public static class UserPaths
{
    public static string Home => Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);

    /// <summary>%APPDATA%</summary>
    public static string RoamingAppData => Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);

    /// <summary>%LOCALAPPDATA%</summary>
    public static string LocalAppData => Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);

    /// <summary>Mactatus가 쓰는 폴더(설정 등).</summary>
    public static string MactatusData => Path.Combine(RoamingAppData, "Mactatus");

    /// <summary>임시 작업 폴더(claude 실행 위치 등).</summary>
    public static string MactatusLocal => Path.Combine(LocalAppData, "Mactatus");
}

/// <summary>다른 프로그램이 쓰는 중인 파일도 막지 않고 읽는다(읽기 전용).</summary>
public static class SharedFile
{
    public static byte[]? ReadAllBytes(string path)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var memory = new MemoryStream(stream.CanSeek ? (int)Math.Min(stream.Length, int.MaxValue) : 0);
            stream.CopyTo(memory);
            return memory.ToArray();
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return null;
        }
    }

    public static string? ReadAllText(string path) =>
        ReadAllBytes(path) is { } bytes ? System.Text.Encoding.UTF8.GetString(bytes) : null;
}

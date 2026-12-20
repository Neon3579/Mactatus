using System.Globalization;

namespace Mactatus.Core.Island;

/// <summary>
/// 지금 재생 중인 미디어(Windows 미디어 세션 한 개). 위치는 <see cref="PositionAt"/> 시각의 값이고,
/// 재생 중이면 그 뒤로 흐른 시간을 더해 지금 위치를 추정한다(맥 버전 NowPlaying과 같은 방식).
/// </summary>
public sealed record NowPlaying
{
    /// <summary>재생 중인 앱(AppUserModelID, 예: "Spotify.exe", "MSEdge").</summary>
    public required string AppId { get; init; }

    public required string Title { get; init; }
    public string? Artist { get; init; }
    public string? Album { get; init; }
    public bool IsPlaying { get; init; }

    /// <summary>곡 길이. 모르면(라이브 방송 등) null.</summary>
    public TimeSpan? Duration { get; init; }

    public TimeSpan? Position { get; init; }
    public DateTimeOffset? PositionAt { get; init; }
    public double PlaybackRate { get; init; } = 1;

    /// <summary>앨범아트(PNG·JPEG 바이트). 바뀔 때만 새로 읽는다.</summary>
    public byte[]? Thumbnail { get; init; }

    public bool CanPlayPause { get; init; } = true;
    public bool CanNext { get; init; } = true;
    public bool CanPrevious { get; init; } = true;
    public bool CanSeek { get; init; }

    /// <summary><paramref name="now"/> 시각의 재생 위치 추정. 곡 길이를 넘지 않는다.</summary>
    public TimeSpan? Elapsed(DateTimeOffset now)
    {
        if (Position is not { } position) return null;
        var value = position;
        if (IsPlaying && PositionAt is { } at && now > at)
        {
            var rate = PlaybackRate > 0 && double.IsFinite(PlaybackRate) ? PlaybackRate : 1;
            value += TimeSpan.FromTicks((long)((now - at).Ticks * rate));
        }
        if (value < TimeSpan.Zero) value = TimeSpan.Zero;
        return Duration is { } duration && value > duration ? duration : value;
    }

    /// <summary>제목 아래 한 줄(아티스트 — 앨범).</summary>
    public string Subtitle => string.Join(" — ", new[] { Artist, Album }.Where(part => !string.IsNullOrWhiteSpace(part)));
}

public static class MediaFormat
{
    /// <summary>"3:05", 한 시간이 넘으면 "1:02:03".</summary>
    public static string Time(TimeSpan value)
    {
        var total = (long)Math.Max(0, Math.Floor(value.TotalSeconds));
        return total >= 3600
            ? string.Create(CultureInfo.InvariantCulture, $"{total / 3600}:{total / 60 % 60:00}:{total % 60:00}")
            : string.Create(CultureInfo.InvariantCulture, $"{total / 60}:{total % 60:00}");
    }

    /// <summary>
    /// 앱 ID에서 보여줄 이름을 짐작한다(시작 메뉴에서 이름을 못 찾았을 때).
    /// "Spotify.exe" → "Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" → "Spotify".
    /// </summary>
    public static string AppName(string appId)
    {
        var name = appId;
        var bang = name.LastIndexOf('!');
        if (bang >= 0 && bang < name.Length - 1) name = name[(bang + 1)..];
        if (name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) name = name[..^4];
        var slash = name.LastIndexOfAny(['\\', '/']);
        if (slash >= 0) name = name[(slash + 1)..];
        return name.Length == 0 ? appId : name;
    }
}

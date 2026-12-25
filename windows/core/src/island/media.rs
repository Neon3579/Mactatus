//! 지금 재생 중인 미디어(Windows 미디어 세션 한 개). 위치는 `position_at` 시각의 값이고,
//! 재생 중이면 그 뒤로 흐른 시간을 더해 지금 위치를 추정한다(맥 버전 NowPlaying과 같은 방식).

use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    /// 재생 중인 앱(AppUserModelID, 예: "Spotify.exe", "MSEdge")
    pub app_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub is_playing: bool,
    /// 곡 길이(밀리초). 모르면(라이브 방송 등) `None`
    pub duration_ms: Option<i64>,
    pub position_ms: Option<i64>,
    /// 위치를 잰 시각(UTC 밀리초)
    pub position_at: Option<i64>,
    pub playback_rate: f64,
    /// 앨범아트(PNG·JPEG 바이트). 바뀔 때만 새로 읽는다
    pub thumbnail: Option<Arc<Vec<u8>>>,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub can_seek: bool,
}

impl NowPlaying {
    pub fn new(app_id: impl Into<String>, title: impl Into<String>) -> NowPlaying {
        NowPlaying {
            app_id: app_id.into(),
            title: title.into(),
            artist: None,
            album: None,
            is_playing: false,
            duration_ms: None,
            position_ms: None,
            position_at: None,
            playback_rate: 1.0,
            thumbnail: None,
            can_play_pause: true,
            can_next: true,
            can_previous: true,
            can_seek: false,
        }
    }

    /// `now` 시각의 재생 위치 추정(밀리초). 곡 길이를 넘지 않는다.
    pub fn elapsed(&self, now: i64) -> Option<i64> {
        let mut value = self.position_ms?;
        if let Some(at) = self.position_at.filter(|at| self.is_playing && now > *at) {
            let rate = if self.playback_rate > 0.0 && self.playback_rate.is_finite() { self.playback_rate } else { 1.0 };
            value += ((now - at) as f64 * rate) as i64;
        }
        let value = value.max(0);
        Some(self.duration_ms.map_or(value, |duration| value.min(duration)))
    }

    /// 제목 아래 한 줄(아티스트 — 앨범).
    pub fn subtitle(&self) -> String {
        [&self.artist, &self.album]
            .into_iter()
            .flatten()
            .filter(|part| !part.trim().is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" — ")
    }
}

/// 새 곡이 나오기 시작한 때를 알아본다.
#[derive(Default)]
pub struct TrackWatch {
    /// 처음 읽은 것인지 가리려고
    ready: bool,
    /// 마지막으로 재생한 곡(앱 ID, 제목). 아티스트는 제목보다 늦게 바뀌는 앱이 있어서 보지 않는다
    heard: Option<(String, String)>,
}

impl TrackWatch {
    /// 새 곡이 나오기 시작했으면 true. 멈췄다 이어 듣거나 위치만 바뀐 것, 켜기 전부터 나오던 곡은 새 곡이 아니다.
    pub fn starts(&mut self, playing: Option<&NowPlaying>) -> bool {
        let first = !std::mem::replace(&mut self.ready, true);
        // 곡이 바뀌는 사이에는 새 제목이 멈춤 상태로 먼저 오기도 하므로 재생 중일 때만 센다
        let Some(playing) = playing.filter(|playing| playing.is_playing) else { return false };
        let track = (playing.app_id.clone(), playing.title.clone());
        if self.heard.as_ref() == Some(&track) {
            return false;
        }
        self.heard = Some(track);
        !first
    }
}

/// 그 곡이나 영상을 이미 보고 있는지. 브라우저 탭과 대부분의 플레이어는 창 제목에 곡 이름을 적는다
/// (같은 브라우저에서 다른 탭을 보고 있으면 아니다).
pub fn is_on_screen(playing: &NowPlaying, front_title: &str) -> bool {
    front_title.contains(playing.title.trim())
}

/// "3:05", 한 시간이 넘으면 "1:02:03".
pub fn format_time(ms: i64) -> String {
    let total = ms.max(0) / 1000;
    if total >= 3600 {
        format!("{}:{:02}:{:02}", total / 3600, total / 60 % 60, total % 60)
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

/// 앱 ID에서 보여줄 이름을 짐작한다(시작 메뉴에서 이름을 못 찾았을 때).
/// "Spotify.exe" → "Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" → "Spotify".
pub fn app_name(app_id: &str) -> String {
    let mut name = app_id;
    if let Some(bang) = name.rfind('!').filter(|bang| *bang + 1 < name.len()) {
        name = &name[bang + 1..];
    }
    if let Some(stem) = crate::fmt::strip_suffix_ignore_ascii_case(name, ".exe") {
        name = stem;
    }
    if let Some(slash) = name.rfind(['\\', '/']) {
        name = &name[slash + 1..];
    }
    if name.is_empty() { app_id.to_owned() } else { name.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_elapsed() {
        let at = 1_000_000;
        let playing = NowPlaying {
            is_playing: true,
            duration_ms: Some(200_000),
            position_ms: Some(60_000),
            position_at: Some(at),
            ..NowPlaying::new("Spotify.exe", "곡")
        };
        assert_eq!(playing.elapsed(at + 10_000), Some(70_000), "재생 중이면 흐른 만큼");
        assert_eq!(NowPlaying { playback_rate: 2.0, ..playing.clone() }.elapsed(at + 10_000), Some(80_000), "2배속");
        assert_eq!(playing.elapsed(at + 3_600_000), Some(200_000), "곡 길이를 넘지 않음");
        assert_eq!(NowPlaying { is_playing: false, ..playing.clone() }.elapsed(at + 10_000), Some(60_000), "멈췄으면 그대로");
        assert_eq!(NowPlaying { position_ms: None, ..playing.clone() }.elapsed(at), None, "위치 모름");
        let both = NowPlaying { artist: Some("가수".into()), album: Some("앨범".into()), ..playing.clone() };
        assert_eq!(both.subtitle(), "가수 — 앨범", "부제");
        let blank = NowPlaying { artist: Some("가수".into()), album: Some(" ".into()), ..playing };
        assert_eq!(blank.subtitle(), "가수", "빈 앨범 빼기");
    }

    #[test]
    fn notices_only_new_songs() {
        let song = |title: &str, is_playing| NowPlaying { is_playing, ..NowPlaying::new("Spotify.exe", title) };
        let mut watch = TrackWatch::default();
        assert!(!watch.starts(Some(&song("가", true))), "켜기 전부터 나오던 곡");
        assert!(!watch.starts(Some(&song("가", false))), "멈춤");
        assert!(!watch.starts(Some(&song("가", true))), "이어 듣기");
        assert!(watch.starts(Some(&song("나", true))), "다음 곡");
        assert!(!watch.starts(Some(&song("다", false))), "아직 나오지 않음");
        assert!(watch.starts(Some(&song("다", true))), "멈춤 상태로 제목이 먼저 와도 놓치지 않음");
        assert!(!watch.starts(None), "앱을 끔");
        assert!(!watch.starts(Some(&NowPlaying { artist: Some("가수".into()), ..song("다", true) })), "아티스트만 늦게 옴");

        let mut silent = TrackWatch::default();
        assert!(!silent.starts(None));
        assert!(silent.starts(Some(&song("가", true))), "켠 뒤에 듣기 시작함");
    }

    #[test]
    fn knows_what_is_already_on_screen() {
        let song = NowPlaying::new("Spotify.exe", "Midnight City");
        assert!(is_on_screen(&song, "M83 - Midnight City"), "플레이어를 보고 있음");
        assert!(!is_on_screen(&song, "보고서.docx - Word"));
        let video = NowPlaying::new("Chrome", "여행 영상");
        assert!(is_on_screen(&video, "(3) 여행 영상 - YouTube - Chrome"));
        assert!(!is_on_screen(&video, "메일함 - Chrome"), "같은 브라우저의 다른 탭을 보는 중");
        assert!(!is_on_screen(&song, ""), "맨 앞 창을 못 읽음");
    }

    #[test]
    fn formats_time_and_app_name() {
        assert_eq!(format_time(0), "0:00");
        assert_eq!(format_time(185_900), "3:05", "내림");
        assert_eq!(format_time(3_723_000), "1:02:03", "한 시간 넘음");
        assert_eq!(app_name("Spotify.exe"), "Spotify", "exe");
        assert_eq!(app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify", "스토어 앱");
        assert_eq!(app_name("MSEdge"), "MSEdge", "그대로");
        assert_eq!(app_name(r"C:\Program Files\VLC\vlc.EXE"), "vlc", "경로");
        assert_eq!(app_name("멜론.exe"), "멜론", "한글 이름");
        assert_eq!(app_name("가나"), "가나", "짧은 한글 이름");
    }
}

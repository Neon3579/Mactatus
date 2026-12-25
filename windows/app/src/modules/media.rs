//! 지금 재생 중인 음악(Windows 미디어 세션, 공식 API GlobalSystemMediaTransportControlsSessionManager).
//! 작업 스레드에서 세션을 지켜보다가 바뀌면(제목·재생 상태·위치) 다시 읽어 UI 스레드로 보낸다.
//! 앨범아트는 곡이 바뀔 때만 읽는다.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use mactatus_core::island::media::{self as rules, NowPlaying, TrackWatch};
use mactatus_core::{log, time};
use windows::ApplicationModel::AppInfo;
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status, MediaPropertiesChangedEventArgs, PlaybackInfoChangedEventArgs,
    TimelinePropertiesChangedEventArgs,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{HSTRING, RuntimeType};

use super::notifications::{read_stream, ticks_to_ms};
use super::{ModuleEvent, Post, Signal};
use crate::image::{self, Image};
use crate::island::Tab;

/// 지금 곡(없으면 `None`)과 앨범아트·앱 이름.
pub struct Update {
    pub playing: Option<NowPlaying>,
    pub art: Option<Image>,
    pub app_name: String,
}

pub enum Control {
    PlayPause,
    Next,
    Previous,
    /// 0~1
    Seek(f64),
}

enum Request {
    Changed,
    Control(Control),
    Stop,
}

pub struct Media {
    pub playing: Option<NowPlaying>,
    pub art: Option<Image>,
    pub app_name: String,
    tracks: TrackWatch,
    requests: Sender<Request>,
}

impl Media {
    pub fn start(post: Post) -> Media {
        let (requests, receiver) = mpsc::channel();
        let sender = requests.clone();
        let spawned = std::thread::Builder::new().name("Mactatus 음악".into()).spawn(move || {
            let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
            worker(&post, &sender, &receiver);
            if initialized {
                unsafe { RoUninitialize() };
            }
        });
        if spawned.is_err() {
            log::error("media", "음악 스레드를 만들지 못했어요.");
        }
        Media { playing: None, art: None, app_name: String::new(), tracks: TrackWatch::default(), requests }
    }

    pub fn handle(&mut self, update: Update, signals: &mut Vec<Signal>) {
        self.playing = update.playing;
        self.art = update.art;
        self.app_name = update.app_name;
        if self.tracks.starts(self.playing.as_ref())
            && let Some(playing) = &self.playing
            && !rules::is_on_screen(playing, &crate::shell::front_title())
        {
            signals.push(Signal::Glance(Tab::Media));
        }
        signals.push(Signal::Changed);
    }

    pub fn control(&self, control: Control) {
        let _ = self.requests.send(Request::Control(control));
    }

    /// 미니에 보일 만한지(재생 중).
    pub fn is_playing(&self) -> bool {
        self.playing.as_ref().is_some_and(|playing| playing.is_playing)
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Stop);
    }
}

/// 지금 세션과 거기 건 바뀜 알림.
struct Watched {
    session: Session,
    tokens: [Option<EventRegistrationToken>; 3],
}

impl Watched {
    fn new(session: Session, sender: &Sender<Request>) -> Watched {
        let tokens = [
            session.MediaPropertiesChanged(&changed::<Session, MediaPropertiesChangedEventArgs>(sender)).ok(),
            session.PlaybackInfoChanged(&changed::<Session, PlaybackInfoChangedEventArgs>(sender)).ok(),
            session.TimelinePropertiesChanged(&changed::<Session, TimelinePropertiesChangedEventArgs>(sender)).ok(),
        ];
        Watched { session, tokens }
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        let [media, playback, timeline] = self.tokens;
        if let Some(token) = media {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

/// 바뀌면 작업 스레드를 깨우는 알림 처리기.
fn changed<S: RuntimeType + 'static, A: RuntimeType + 'static>(sender: &Sender<Request>) -> TypedEventHandler<S, A> {
    let sender = sender.clone();
    TypedEventHandler::new(move |_, _| {
        let _ = sender.send(Request::Changed);
        Ok(())
    })
}

fn worker(post: &Post, sender: &Sender<Request>, receiver: &Receiver<Request>) {
    let Ok(manager) = Manager::RequestAsync().and_then(|operation| operation.get()) else {
        log::error("media", "미디어 세션을 읽지 못했어요.");
        return;
    };
    let changed = sender.clone();
    let token = manager
        .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = changed.send(Request::Changed);
            Ok(())
        }))
        .ok();
    let mut watched: Option<Watched> = None;
    let mut last_track: Option<(String, String, String, String)> = None;
    let mut art: Option<Image> = None;
    let mut last_sent: Option<(Option<NowPlaying>, Option<u64>)> = None;
    loop {
        // 세션이 바뀌었으면 새 세션에 알림을 건다
        let current = manager.GetCurrentSession().ok();
        let same = match (&watched, &current) {
            (Some(watched), Some(current)) => watched.session == *current,
            (None, None) => true,
            _ => false,
        };
        if !same {
            watched = current.map(|session| Watched::new(session, sender));
        }
        let (playing, app_name) = match &watched {
            Some(watched) => read(&watched.session),
            None => (None, String::new()),
        };
        // 곡이 바뀔 때만 앨범아트를 다시 읽는다
        let track = playing.as_ref().map(|playing| {
            (playing.app_id.clone(), playing.title.clone(), playing.artist.clone().unwrap_or_default(), playing.album.clone().unwrap_or_default())
        });
        if track != last_track {
            art = watched.as_ref().filter(|_| track.is_some()).and_then(|watched| read_art(&watched.session));
            last_track = track;
        }
        let key = (playing.clone(), art.as_ref().map(|art| art.id));
        if last_sent.as_ref() != Some(&key) {
            last_sent = Some(key);
            post(ModuleEvent::Media(Update { playing, art: art.clone(), app_name }));
        }

        let Ok(request) = receiver.recv() else { break };
        let mut requests = vec![request];
        // 한꺼번에 여러 번 바뀌면 한 번만 읽는다
        std::thread::sleep(Duration::from_millis(80));
        requests.extend(receiver.try_iter());
        let mut stop = false;
        for request in requests {
            match request {
                Request::Stop => stop = true,
                Request::Changed => {}
                Request::Control(control) => {
                    if let Some(watched) = &watched {
                        run_control(&watched.session, control);
                    }
                }
            }
        }
        if stop {
            break;
        }
    }
    drop(watched);
    if let Some(token) = token {
        let _ = manager.RemoveCurrentSessionChanged(token);
    }
}

fn run_control(session: &Session, control: Control) {
    let result = match control {
        Control::PlayPause => session.TryTogglePlayPauseAsync().and_then(|operation| operation.get()),
        Control::Next => session.TrySkipNextAsync().and_then(|operation| operation.get()),
        Control::Previous => session.TrySkipPreviousAsync().and_then(|operation| operation.get()),
        Control::Seek(fraction) => (|| {
            let timeline = session.GetTimelineProperties()?;
            let start = timeline.StartTime()?.Duration;
            let end = timeline.EndTime()?.Duration;
            let target = start + ((end - start) as f64 * fraction.clamp(0.0, 1.0)) as i64;
            session.TryChangePlaybackPositionAsync(target)?.get()
        })(),
    };
    if result.is_err() {
        log::error("media", "재생을 조작하지 못했어요.");
    }
}

/// 지금 세션의 곡 정보(앨범아트는 따로).
fn read(session: &Session) -> (Option<NowPlaying>, String) {
    let app_id = session.SourceAppUserModelId().map(|id| id.to_string()).unwrap_or_default();
    let Some(properties) = session.TryGetMediaPropertiesAsync().and_then(|operation| operation.get()).ok() else {
        return (None, String::new());
    };
    let text = |value: windows::core::Result<HSTRING>| value.ok().map(|value| value.to_string().trim().to_owned()).filter(|value| !value.is_empty());
    let Some(title) = text(properties.Title()) else { return (None, String::new()) };
    let mut playing = NowPlaying::new(app_id.clone(), title);
    playing.artist = text(properties.Artist()).or_else(|| text(properties.AlbumArtist()));
    playing.album = text(properties.AlbumTitle());
    if let Ok(info) = session.GetPlaybackInfo() {
        playing.is_playing = info.PlaybackStatus().is_ok_and(|status| status == Status::Playing);
        if let Some(rate) = info.PlaybackRate().ok().and_then(|rate| rate.Value().ok()) {
            playing.playback_rate = rate;
        }
        if let Ok(controls) = info.Controls() {
            playing.can_play_pause = controls.IsPlayPauseToggleEnabled().unwrap_or(false)
                || controls.IsPlayEnabled().unwrap_or(false)
                || controls.IsPauseEnabled().unwrap_or(false);
            playing.can_next = controls.IsNextEnabled().unwrap_or(false);
            playing.can_previous = controls.IsPreviousEnabled().unwrap_or(false);
            playing.can_seek = controls.IsPlaybackPositionEnabled().unwrap_or(false);
        }
    }
    if let Ok(timeline) = session.GetTimelineProperties() {
        let start = timeline.StartTime().map(|time| time.Duration).unwrap_or(0);
        let end = timeline.EndTime().map(|time| time.Duration).unwrap_or(0);
        let position = timeline.Position().map(|time| time.Duration).unwrap_or(0);
        if end > start {
            playing.duration_ms = Some((end - start) / 10_000);
            playing.position_ms = Some((position - start).max(0) / 10_000);
            let updated = timeline.LastUpdatedTime().map(|time| time.UniversalTime).unwrap_or(0);
            playing.position_at = Some(if updated > 0 { ticks_to_ms(updated) } else { time::now_ms() });
        }
    }
    let app_name = AppInfo::GetFromAppUserModelId(&HSTRING::from(app_id.as_str()))
        .and_then(|info| info.DisplayInfo())
        .and_then(|display| display.DisplayName())
        .map(|name| name.to_string())
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| rules::app_name(&app_id));
    (Some(playing), app_name)
}

fn read_art(session: &Session) -> Option<Image> {
    let properties = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let reference = properties.Thumbnail().ok()?;
    image::decode(&read_stream(&reference)?, 256)
}

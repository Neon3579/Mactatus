//! 파일 아이콘·미리보기(탐색기 축소판). 탐색기 확장이 느릴 수 있어 작업 스레드(STA)에서 읽고, 결과를 UI 스레드에 모아 둔다.
//! OneDrive에만 있는 파일도 탐색기 캐시의 미리보기를 쓰므로 파일을 받지 않는다.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;

use mactatus_core::log;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

use super::{ModuleEvent, Post};
use crate::image::{self, Image};

/// 무엇을 읽을지.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// 미리보기가 있으면 그것, 없으면 파일 형식 아이콘(목록·트레이용, 작은 크기)
    Icon,
    /// 그림 미리보기만(스크린샷용, 큰 크기)
    Thumbnail,
}

impl Look {
    fn key(self, path: &str) -> String {
        format!("{}|{path}", if self == Look::Icon { "i" } else { "t" })
    }
}

const FILE_BUDGET: usize = 20 << 20;
const _: () = assert!(FILE_BUDGET + super::clipboard::VISIBLE_ROWS * 2 * (super::clipboard::THUMB_EDGE as usize).pow(2) * 4 <= 32 << 20);

pub struct Icons {
    _lifetime: Arc<()>,
    cache: HashMap<String, Option<Image>>,
    pending: HashSet<String>,
    requests: Sender<(String, String, Look)>,
}

impl Icons {
    pub fn start(post: Post) -> Icons {
        let (requests, receiver) = mpsc::channel::<(String, String, Look)>();
        let lifetime = Arc::new(());
        let owner = Arc::downgrade(&lifetime);
        let spawned = std::thread::Builder::new().name("Mactatus 아이콘".into()).spawn(move || {
            let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            while let Ok((key, path, look)) = receiver.recv() {
                if owner.upgrade().is_none() { break; }
                let image = match look {
                    Look::Icon => image::shell_image(&path, 96, false),
                    Look::Thumbnail => image::shell_image(&path, 320, true),
                };
                if owner.upgrade().is_none() { break; }
                post(ModuleEvent::Icon(key, image));
            }
            if initialized {
                unsafe { CoUninitialize() };
            }
        });
        if spawned.is_err() {
            log::error("icons", "아이콘 스레드를 만들지 못했어요.");
        }
        Icons { _lifetime: lifetime, cache: HashMap::new(), pending: HashSet::new(), requests }
    }

    /// 아직 없으면 읽어 달라고 한다.
    pub fn request(&mut self, path: &str, look: Look) {
        let key = look.key(path);
        if self.cache.contains_key(&key) || self.pending.contains(&key) {
            return;
        }
        self.pending.insert(key.clone());
        let _ = self.requests.send((key, path.to_owned(), look));
    }

    pub fn get(&self, path: &str, look: Look) -> Option<&Image> {
        self.cache.get(&look.key(path)).and_then(Option::as_ref)
    }

    /// 읽은 결과. 들고 있던 요청이면 true.
    pub fn received(&mut self, key: String, image: Option<Image>) -> bool {
        if !self.pending.remove(&key) {
            return false;
        }
        // 오래 켜 두어도 쌓이지 않게 한다(필요하면 다시 읽는다)
        let image = image.filter(|image| image.pixels.len() <= FILE_BUDGET);
        let bytes = self.cache.values().flatten().map(|i| i.pixels.len()).sum::<usize>();
        if self.cache.len() >= 300 || bytes + image.as_ref().map_or(0, |i| i.pixels.len()) > FILE_BUDGET {
            self.cache.clear();
        }
        self.cache.insert(key, image);
        true
    }
}

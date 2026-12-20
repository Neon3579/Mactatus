//! 폴더 지켜보기(ReadDirectoryChangesW): 다운로드·스크린샷 폴더에 파일이 생기고·바뀌고·이름이 바뀌고·지워지는 것.
//! 작업 스레드가 알림을 기다리다 받은 것을 묶어서 보낸다. 끝낼 때는 기다리던 읽기를 취소한다.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mactatus_core::log;
use windows::Win32::Foundation::{ERROR_IO_PENDING, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE, FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING, ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::core::HSTRING;

/// 폴더에서 일어난 일(전체 경로).
#[derive(Clone, Debug)]
pub enum Change {
    Added(String),
    Removed(String),
    Modified(String),
    Renamed(String, String),
    /// 너무 많이 바뀌어 놓친 것이 있음(다시 훑어본다)
    Overflow,
}

pub struct FolderWatch {
    handle: Arc<OwnedHandle>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl FolderWatch {
    pub fn start(folder: &Path, filter: FILE_NOTIFY_CHANGE, on_change: impl Fn(Vec<Change>) + Send + 'static) -> Option<FolderWatch> {
        let raw = unsafe {
            CreateFileW(
                &HSTRING::from(folder.as_os_str()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .ok()?;
        let handle = Arc::new(unsafe { OwnedHandle::from_raw_handle(raw.0) });
        let stop = Arc::new(AtomicBool::new(false));
        let (thread_handle, thread_stop) = (handle.clone(), stop.clone());
        let folder = folder.to_path_buf();
        let thread = std::thread::Builder::new()
            .name("Mactatus 폴더 지켜보기".into())
            .spawn(move || watch(&folder, &thread_handle, &thread_stop, filter, &on_change));
        let Ok(thread) = thread else {
            log::error("watch", "폴더 지켜보기 스레드를 만들지 못했어요.");
            return None;
        };
        Some(FolderWatch { handle, stop, thread: Some(thread) })
    }
}

impl Drop for FolderWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // 겹친(overlapped) 읽기를 취소해야 `GetOverlappedResult` 대기가 풀린다.
        unsafe {
            let _ = CancelIoEx(HANDLE(self.handle.as_raw_handle()), None);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn watch(folder: &Path, handle: &OwnedHandle, stop: &AtomicBool, filter: FILE_NOTIFY_CHANGE, on_change: &dyn Fn(Vec<Change>)) {
    // 4바이트 단위로 맞춘 버퍼
    let mut buffer = vec![0u32; 16 * 1024];
    let directory = HANDLE(handle.as_raw_handle());
    loop {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let mut overlapped = OVERLAPPED::default();
        let mut bytes = 0u32;
        let issued = unsafe {
            ReadDirectoryChangesW(
                directory,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * 4) as u32,
                false,
                filter,
                None,
                Some(&mut overlapped),
                None,
            )
        };
        if let Err(error) = issued
            && error.code() != ERROR_IO_PENDING.to_hresult()
        {
            log::error("watch", "폴더를 지켜보지 못하게 됐어요.");
            return;
        }
        // Drop이 요청 직전에 취소했다면 여기서 다시 취소한다. 이 핸들의 유일한
        // 요청이 끝나야 버퍼와 OVERLAPPED를 읽거나 해제할 수 있다.
        if stop.load(Ordering::Acquire) {
            unsafe { let _ = CancelIoEx(directory, Some(&overlapped)); }
        }
        let done = unsafe { GetOverlappedResult(directory, &overlapped, &mut bytes, true) };
        if stop.load(Ordering::Acquire) || done.is_err() {
            return;
        }
        if bytes == 0 {
            on_change(vec![Change::Overflow]);
            continue;
        }
        let changes = parse(folder, &buffer, bytes as usize);
        if !changes.is_empty() {
            on_change(changes);
        }
    }
}

fn parse(folder: &Path, buffer: &[u32], length: usize) -> Vec<Change> {
    if length > size_of_val(buffer) { return vec![Change::Overflow]; }
    let base = buffer.as_ptr().cast::<u8>();
    let mut changes = Vec::new();
    let mut offset = 0usize;
    let mut old_name: Option<String> = None;
    loop {
        let header = std::mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName);
        if length - offset < header {
            return vec![Change::Overflow];
        }
        let entry = unsafe { base.add(offset).cast::<FILE_NOTIFY_INFORMATION>() };
        let next = unsafe { (*entry).NextEntryOffset } as usize;
        let name_bytes = unsafe { (*entry).FileNameLength } as usize;
        let limit = if next == 0 { length - offset } else { next };
        if limit > length - offset || !next.is_multiple_of(4) || name_bytes == 0 || !name_bytes.is_multiple_of(2)
            || name_bytes > limit.saturating_sub(header) {
            return vec![Change::Overflow];
        }
        let name = unsafe { std::slice::from_raw_parts(base.add(offset + header).cast::<u16>(), name_bytes / 2) };
        let path = full_path(folder, &String::from_utf16_lossy(name));
        match unsafe { (*entry).Action } {
            FILE_ACTION_ADDED => changes.push(Change::Added(path)),
            FILE_ACTION_REMOVED => changes.push(Change::Removed(path)),
            FILE_ACTION_MODIFIED => {
                // 한 번에 같은 파일이 여러 번 바뀌었으면 하나만
                if !changes.iter().any(|change| matches!(change, Change::Modified(existing) if *existing == path)) {
                    changes.push(Change::Modified(path));
                }
            }
            FILE_ACTION_RENAMED_OLD_NAME => old_name = Some(path),
            FILE_ACTION_RENAMED_NEW_NAME => match old_name.take() {
                Some(old) => changes.push(Change::Renamed(old, path)),
                None => changes.push(Change::Added(path)),
            },
            _ => {}
        }
        if next == 0 { break; }
        offset += next;
    }
    changes
}

fn full_path(folder: &Path, name: &str) -> String {
    let mut path = PathBuf::from(folder);
    path.push(name);
    path.to_string_lossy().into_owned()
}

/// 폴더에서 가장 최근 파일 몇 개(숨김·시스템·임시 파일과 `skip`이 고른 것은 뺀다). 작업 스레드에서 부른다.
pub fn recent_files(folder: &Path, count: usize, skip: impl Fn(&str) -> bool) -> Vec<FileEntry> {
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const TEMPORARY: u32 = 0x100;
    use std::os::windows::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(folder) else {
        log::error("watch", "폴더를 읽지 못했어요.");
        return Vec::new();
    };
    let mut files: Vec<FileEntry> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            if !metadata.is_file() || metadata.file_attributes() & (HIDDEN | SYSTEM | TEMPORARY) != 0 {
                return None;
            }
            let path = entry.path().to_string_lossy().into_owned();
            if skip(&path) {
                return None;
            }
            let created = metadata.created().ok().map(mactatus_core::time::system_time_ms).unwrap_or(0);
            let modified = metadata.modified().ok().map(mactatus_core::time::system_time_ms).unwrap_or(0);
            Some(FileEntry { name: entry.file_name().to_string_lossy().into_owned(), path, size: metadata.len(), time: created.max(modified) })
        })
        .collect();
    files.sort_by_key(|entry| std::cmp::Reverse(entry.time));
    files.truncate(count);
    files
}

/// 목록에 보일 파일 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    pub path: String,
    pub name: String,
    pub size: u64,
    /// 만든 때와 바꾼 때 중 늦은 것(UTC 밀리초)
    pub time: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_FILE_NAME;

    #[test]
    fn rejects_broken_records() {
        for record in [[1, 1, 2, 65], [0, 1, 3, 65], [0, 1, 10, 65]] {
            assert!(matches!(parse(Path::new("."), &record, 16).as_slice(), [Change::Overflow]));
        }
        assert!(matches!(parse(Path::new("."), &[0, 1, 2, 65], 14).as_slice(), [Change::Added(_)]));
    }

    #[test]
    fn receives_changes_and_stops_while_idle() {
        let folder = std::env::temp_dir().join(format!("mactatus-watch-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let watch = FolderWatch::start(&folder, FILE_NOTIFY_CHANGE_FILE_NAME, move |batch| {
            let _ = tx.send(batch);
        }).unwrap();
        let mut received = false;
        for i in 0..40 {
            std::fs::write(folder.join(i.to_string()), []).unwrap();
            if let Ok(batch) = rx.recv_timeout(Duration::from_millis(50))
                && batch.iter().any(|change| matches!(change, Change::Added(_))) {
                received = true;
                break;
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(watch);
            tx.send(()).unwrap();
        });
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        assert!(received);
    }
}

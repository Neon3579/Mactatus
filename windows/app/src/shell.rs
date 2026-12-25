//! 탐색기에 맡기는 일: 파일·주소 열기, 폴더에서 보기, 휴지통, 끌어서 꺼내기, 알려진 폴더 위치.

use std::path::{Path, PathBuf};

use mactatus_core::log;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING, ILFree, KF_FLAG_DEFAULT, SHCreateShellItemArrayFromIDLists,
    SHDoDragDrop, SHFILEOPSTRUCTW, SHFileOperationW, SHGetKnownFolderPath, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow, WS_EX_TOOLWINDOW,
};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR, w};

use crate::win::{own, raw, wide};

fn execute(verb: PCWSTR, target: &str) -> bool {
    let result = unsafe { ShellExecuteW(HWND::default(), verb, &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // 32 이하면 실패
    result.0 as usize > 32
}

/// 파일·폴더를 기본 앱으로 연다.
pub fn open_path(path: &str) {
    if !execute(w!("open"), path) {
        log::error("shell", "파일을 열지 못했어요.");
    }
}

/// 그림을 편집 앱으로 연다(없으면 그냥 연다).
pub fn edit_path(path: &str) {
    if !execute(w!("edit"), path) {
        open_path(path);
    }
}

/// 설정 화면 등 주소(ms-settings: …)를 연다.
pub fn open_uri(uri: &str) {
    if !execute(w!("open"), uri) {
        log::error("shell", "설정 화면을 열지 못했어요.");
    }
}

/// 앱 ID(AppUserModelID)와 앱 이름으로 해당 프로그램을 앞으로 띄우거나 실행한다.
/// - 패키지(UWP/MSIX) 앱은 `shell:AppsFolder\<AUMID>`로 Windows 공식 활성화
/// - 일반 Win32 앱은 이미 떠 있는 창이 있으면 중복 창을 열지 않고 바로 포커스하고,
///   트레이로 숨어 있거나 꺼져 있으면 `shell:AppsFolder` 또는 실행 파일 경로로 깨운다.
pub fn open_app(app_id: &str, app_name: &str) {
    let app_id = app_id.trim();
    let app_name = app_name.trim();
    if app_id.is_empty() && app_name.is_empty() {
        return;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if is_packaged_aumid(app_id)
        && execute(w!("open"), &format!("shell:AppsFolder\\{app_id}"))
    {
        return;
    }
    if focus_running_app(app_id, app_name) {
        return;
    }
    if !app_id.is_empty() {
        let apps_target = format!("shell:AppsFolder\\{app_id}");
        if exists_in_shell(&apps_target) && execute(w!("open"), &apps_target) {
            return;
        }
        if let Some(exe) = resolve_app_exe(app_id)
            && execute(w!("open"), &exe)
        {
            return;
        }
        if execute(w!("open"), &apps_target) {
            return;
        }
    }
    log::error("shell", "앱을 열지 못했어요.");
}

fn is_packaged_aumid(app_id: &str) -> bool {
    app_id.contains('!') && app_id.contains('_') && !app_id.contains('\\')
}

fn exists_in_shell(target: &str) -> bool {
    let mut pidl = std::ptr::null_mut();
    let ok = unsafe { SHParseDisplayName(&HSTRING::from(target), None, &mut pidl, 0, None) }.is_ok() && !pidl.is_null();
    if !pidl.is_null() {
        unsafe { ILFree(Some(pidl.cast_const())) };
    }
    ok
}

/// `{KNOWNFOLDER-GUID}\Sub\App.exe` 또는 `C:\...\App.exe` 형태의 AUMID를 실제 실행 파일 경로로 푼다.
fn resolve_app_exe(app_id: &str) -> Option<String> {
    if Path::new(app_id).is_file() {
        return Some(app_id.to_owned());
    }
    let rest = app_id.strip_prefix('{')?;
    let (guid_str, tail) = rest.split_once("}\\")?;
    let guid = parse_guid(guid_str)?;
    let base = known_folder(&guid)?;
    let full = base.join(tail);
    full.is_file().then(|| full.to_string_lossy().into_owned())
}

fn parse_guid(s: &str) -> Option<GUID> {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 5 || parts[0].len() != 8 || parts[1].len() != 4 || parts[2].len() != 4 || parts[3].len() != 4 || parts[4].len() != 12 {
        return None;
    }
    let d1 = u32::from_str_radix(parts[0], 16).ok()?;
    let d2 = u16::from_str_radix(parts[1], 16).ok()?;
    let d3 = u16::from_str_radix(parts[2], 16).ok()?;
    let mut d4 = [0u8; 8];
    let tail = format!("{}{}", parts[3], parts[4]);
    for i in 0..8 {
        d4[i] = u8::from_str_radix(&tail[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(GUID::from_values(d1, d2, d3, d4))
}

fn normalize_key(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn aumid_stem(app_id: &str) -> String {
    let trimmed = app_id.trim();
    let tail = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let no_ext = tail.strip_suffix(".exe").or_else(|| tail.strip_suffix(".EXE")).unwrap_or(tail);
    let last = no_ext.rsplit('.').next().unwrap_or(no_ext);
    normalize_key(last)
}

fn focus_running_app(app_id: &str, app_name: &str) -> bool {
    struct Search {
        self_pid: u32,
        id_stem: String,
        name_key: String,
        name_lower: String,
        best_score: u8,
        best_hwnd: HWND,
    }

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return BOOL(1);
        }
        let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        if ex_style & WS_EX_TOOLWINDOW.0 != 0 {
            return BOOL(1);
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == search.self_pid {
            return BOOL(1);
        }
        let iconic = unsafe { IsIconic(hwnd) }.as_bool();
        let title_len = unsafe { GetWindowTextLengthW(hwnd) };
        if !iconic && title_len <= 0 {
            return BOOL(1);
        }
        let mut score = 0u8;
        if let Some(stem) = process_exe_stem(pid)
            && ((!search.id_stem.is_empty() && search.id_stem.chars().count() >= 3 && stem == search.id_stem)
                || (!search.name_key.is_empty() && search.name_key.chars().count() >= 3 && stem == search.name_key))
        {
            score = 2;
        }
        if score == 0 && title_len > 0 && search.name_lower.chars().count() >= 2 {
            let title = window_title(hwnd, (title_len as usize).min(256)).trim().to_lowercase();
            if title == search.name_lower
                || title.ends_with(&format!(" - {}", search.name_lower))
                || title.ends_with(&format!(" — {}", search.name_lower))
            {
                score = 1;
            }
        }
        if score > search.best_score {
            search.best_score = score;
            search.best_hwnd = hwnd;
            if score >= 2 {
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    let mut search = Search {
        self_pid: std::process::id(),
        id_stem: aumid_stem(app_id),
        name_key: normalize_key(app_name),
        name_lower: app_name.to_lowercase(),
        best_score: 0,
        best_hwnd: HWND::default(),
    };
    if search.id_stem.chars().count() < 3 && search.name_lower.chars().count() < 2 {
        return false;
    }
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&mut search as *mut Search) as isize));
    }
    if search.best_hwnd.is_invalid() {
        return false;
    }
    unsafe {
        if IsIconic(search.best_hwnd).as_bool() {
            let _ = ShowWindow(search.best_hwnd, SW_RESTORE);
        }
        SetForegroundWindow(search.best_hwnd).as_bool()
    }
}

fn process_exe_stem(pid: u32) -> Option<String> {
    let process = own(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?)?;
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    unsafe { QueryFullProcessImageNameW(raw(&process), PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size) }.ok()?;
    let path = String::from_utf16_lossy(&buffer[..(size as usize).min(buffer.len())]);
    let stem = Path::new(&path).file_stem()?.to_str()?;
    Some(normalize_key(stem))
}

/// 창 제목의 앞 `limit` 글자.
fn window_title(hwnd: HWND, limit: usize) -> String {
    let mut buffer = vec![0u16; limit + 1];
    let length = unsafe { GetWindowTextW(hwnd, &mut buffer) }.max(0) as usize;
    String::from_utf16_lossy(&buffer[..length])
}

/// 맨 앞 창의 제목. 못 읽으면 빈 글자.
pub fn front_title() -> String {
    window_title(unsafe { GetForegroundWindow() }, 512)
}

/// 항목 목록(PIDL). 다 쓰면 놓는다.
struct Pidls(Vec<*mut ITEMIDLIST>);

impl Pidls {
    fn parse(paths: &[String]) -> Pidls {
        let mut pidls = Vec::new();
        for path in paths {
            let mut pidl = std::ptr::null_mut();
            if unsafe { SHParseDisplayName(&HSTRING::from(path.as_str()), None, &mut pidl, 0, None) }.is_ok() && !pidl.is_null() {
                pidls.push(pidl);
            }
        }
        Pidls(pidls)
    }

    fn as_const(&self) -> Vec<*const ITEMIDLIST> {
        self.0.iter().map(|pidl| pidl.cast_const()).collect()
    }
}

impl Drop for Pidls {
    fn drop(&mut self) {
        for pidl in &self.0 {
            unsafe { ILFree(Some(pidl.cast_const())) };
        }
    }
}

/// 탐색기에서 파일을 선택한 채로 폴더를 연다.
pub fn reveal(path: &str) {
    let pidls = Pidls::parse(&[path.to_owned()]);
    let Some(pidl) = pidls.0.first() else {
        log::error("shell", "폴더를 열지 못했어요.");
        return;
    };
    if unsafe { SHOpenFolderAndSelectItems(pidl.cast_const(), None, 0) }.is_err() {
        log::error("shell", "폴더를 열지 못했어요.");
    }
}

/// 휴지통으로 보낸다(되살릴 수 있다). 휴지통에 넣을 수 없는 파일(네트워크 드라이브, 휴지통보다 큰 파일 등)이면
/// Windows가 완전히 지울지 묻고, 보내지 못하면 이유를 보여준다(`owner` 위에 뜬다).
/// 그 창이 떠 있는 동안에도 메시지가 돌므로, 앱 상태를 빌린 채 부르면 안 된다.
pub fn recycle(owner: HWND, path: &str) {
    // 끝에 빈 글자가 두 개 있어야 한다
    let mut from = wide(path);
    from.push(0);
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: owner,
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        // NOCONFIRMATION만 있으면 휴지통에 못 넣는 파일을 묻지 않고 완전히 지운다. WANTNUKEWARNING이 그때만 묻게 한다
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    let result = unsafe { SHFileOperationW(&mut operation) };
    // 묻는 창에서 그만둔 것은 실패가 아니다
    if result != 0 && !operation.fAnyOperationsAborted.as_bool() {
        log::error("shell", &format!("휴지통으로 보내지 못했어요: 0x{result:X}"));
    }
}

/// 파일들을 다른 앱에 넘기는 자료(끌기·복사).
fn data_object(paths: &[String]) -> Option<IDataObject> {
    let pidls = Pidls::parse(paths);
    if pidls.0.is_empty() {
        return None;
    }
    unsafe {
        let items = SHCreateShellItemArrayFromIDLists(&pidls.as_const()).ok()?;
        items.BindToHandler(None, &BHID_DataObject).ok()
    }
}

/// 파일을 끌어서 꺼낸다(놓을 때까지 돌아오지 않는다). 원본을 옮기지 않도록 복사·바로 가기만 허락한다.
pub fn drag(hwnd: HWND, paths: &[String]) {
    let Some(data) = data_object(paths) else { return };
    unsafe {
        let _ = SHDoDragDrop(hwnd, &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK);
    }
}

/// 알려진 폴더(다운로드·스크린샷) 위치.
pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        text.filter(|text| !text.is_empty()).map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_app_ids_for_window_matching_and_launch() {
        assert!(is_packaged_aumid("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"));
        assert!(!is_packaged_aumid("Chrome"));
        assert!(!is_packaged_aumid(r"{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\Kakao\KakaoTalk\KakaoTalk.exe"));
        assert_eq!(aumid_stem("Chrome"), "chrome");
        assert_eq!(aumid_stem("com.squirrel.Discord.Discord"), "discord");
        assert_eq!(aumid_stem(r"{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\Kakao\KakaoTalk\KakaoTalk.exe"), "kakaotalk");
        assert!(parse_guid("7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E").is_some());
        assert!(parse_guid("not-a-guid").is_none());
    }
}

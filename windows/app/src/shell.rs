//! 탐색기에 맡기는 일: 파일·주소 열기, 폴더에서 보기, 휴지통, 끌어서 꺼내기, 알려진 폴더 위치.

use std::path::PathBuf;

use mactatus_core::log;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, ILFree, KF_FLAG_DEFAULT, SHCreateShellItemArrayFromIDLists,
    SHDoDragDrop, SHFILEOPSTRUCTW, SHFileOperationW, SHGetKnownFolderPath, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, HSTRING, PCWSTR, w};

use crate::win::wide;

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

/// 앱 ID(AppUserModelID)로 앱을 연다.
pub fn open_app(app_id: &str) {
    if !app_id.is_empty() && !execute(w!("open"), &format!("shell:AppsFolder\\{app_id}")) {
        log::error("shell", "앱을 열지 못했어요.");
    }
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

/// 휴지통으로 보낸다(되살릴 수 있다). 보냈으면 true.
pub fn recycle(path: &str) -> bool {
    // 끝에 빈 글자가 두 개 있어야 한다
    let mut from = wide(path);
    from.push(0);
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    let ok = unsafe { SHFileOperationW(&mut operation) } == 0 && !operation.fAnyOperationsAborted.as_bool();
    if !ok {
        log::error("shell", "휴지통으로 보내지 못했어요.");
    }
    ok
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

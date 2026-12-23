//! 사용량 API 요청(WinHTTP). 토큰은 헤더로만 보내고 로그·오류 메시지에 넣지 않는다.
//! - 쿠키를 쓰지 않고, 다른 주소로 넘기는 응답(리디렉션)은 따라가지 않는다(토큰이 다른 곳으로 가지 않게).
//! - 인증서 검사를 끈 요청([`post_local`])은 루프백 주소(127.0.0.1, [::1])로만 보낸다(Antigravity 로컬 서버).

use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::Duration;

use mactatus_core::msg;
use mactatus_core::usage::UsageIssue;
use mactatus_core::usage::net::{self, NetError, UrlParts};
use windows::Win32::NetworkManagement::IpHelper::GetBestInterface;
use windows::Win32::Networking::WinHttp::{
    SECURITY_FLAG_IGNORE_CERT_CN_INVALID, SECURITY_FLAG_IGNORE_CERT_DATE_INVALID, SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE,
    SECURITY_FLAG_IGNORE_UNKNOWN_CA, WINHTTP_ACCESS_TYPE, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
    WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_DECOMPRESSION,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURITY_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

use crate::win::wide;

/// 응답 본문은 이만큼까지만 받는다.
const MAX_BODY: usize = 8 << 20;

pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

pub fn get(url: &str, headers: &[(&str, &str)]) -> Result<Response, UsageIssue> {
    send("GET", url, headers, None)
}

pub fn post_json(url: &str, headers: &[(&str, &str)], json: &str) -> Result<Response, UsageIssue> {
    send("POST", url, headers, Some(("application/json", json.as_bytes())))
}

pub fn post_form(url: &str, headers: &[(&str, &str)], form: &str) -> Result<Response, UsageIssue> {
    send("POST", url, headers, Some(("application/x-www-form-urlencoded", form.as_bytes())))
}

/// 루프백 주소로만 보낸다(자체 서명 인증서를 받아 주고, 프록시를 거치지 않고, 다시 시도하지 않는다).
pub fn post_local(url: &str, headers: &[(&str, &str)], json: &str) -> Result<Response, UsageIssue> {
    let parts = net::split_url(url).ok_or_else(|| UsageIssue::failed(msg!("요청 주소가 잘못됐어요.")))?;
    if !net::is_loopback_host(parts.host) {
        return Err(UsageIssue::failed(msg!("루프백 주소가 아니에요.")));
    }
    let session = session(true).ok_or_else(|| UsageIssue::network(net::friendly_message(NetError::Other, parts.host, true)))?;
    send_once(session, "POST", &parts, headers, Some(("application/json", json.as_bytes())), true)
        .map_err(|error| UsageIssue::network(net::friendly_message(error, parts.host, true)))
}

/// 잠깐 끊긴 경우(시간 초과·주소 찾기·연결)는 2초 뒤 한 번 더 해 본다.
fn send(method: &str, url: &str, headers: &[(&str, &str)], body: Option<(&str, &[u8])>) -> Result<Response, UsageIssue> {
    let parts = split_url_secure(url).ok_or_else(|| UsageIssue::failed(msg!("요청 주소가 잘못됐어요.")))?;
    let session = session(false).ok_or_else(|| UsageIssue::network(net::friendly_message(NetError::Other, parts.host, is_online())))?;
    let mut attempt = 0;
    loop {
        match send_once(session, method, &parts, headers, body, false) {
            Ok(response) => return Ok(response),
            Err(error) if attempt == 0 && net::is_transient(error) => {
                attempt += 1;
                std::thread::sleep(Duration::from_secs(2));
            }
            Err(error) => return Err(UsageIssue::network(net::friendly_message(error, parts.host, is_online()))),
        }
    }
}

/// 외부 요청은 HTTPS만 받는다(평문 `http://`에 토큰을 보내지 않기 위함).
fn split_url_secure(url: &str) -> Option<UrlParts<'_>> {
    let parts = net::split_url(url)?;
    parts.secure.then_some(parts)
}

/// WinHTTP 핸들(세션·연결·요청).
struct Internet(*mut c_void);

// SAFETY: WinHTTP 핸들은 여러 스레드에서 써도 된다(세션은 공유하고, 연결·요청은 만든 스레드에서만 쓴다)
unsafe impl Send for Internet {}
unsafe impl Sync for Internet {}

impl Drop for Internet {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// 세션은 처음 쓸 때 열고 앱이 끝날 때까지 둔다(연결을 다시 쓴다).
fn session(local: bool) -> Option<&'static Internet> {
    static SHARED: OnceLock<Option<Internet>> = OnceLock::new();
    static LOCAL: OnceLock<Option<Internet>> = OnceLock::new();
    let cell = if local { &LOCAL } else { &SHARED };
    cell.get_or_init(|| open_session(local)).as_ref()
}

fn open_session(local: bool) -> Option<Internet> {
    let open = |access: WINHTTP_ACCESS_TYPE| unsafe { WinHttpOpen(w!("Mactatus/0.1"), access, PCWSTR::null(), PCWSTR::null(), 0) };
    let mut handle = open(if local { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY });
    if handle.is_null() && !local {
        // 자동 프록시는 Windows 8.1부터
        handle = open(WINHTTP_ACCESS_TYPE_DEFAULT_PROXY);
    }
    if handle.is_null() {
        mactatus_core::log::error("http", "WinHTTP 세션을 열지 못했어요.");
        return None;
    }
    let session = Internet(handle);
    let (resolve, connect, send, receive) = if local { (3_000, 3_000, 4_000, 4_000) } else { (15_000, 15_000, 30_000, 30_000) };
    unsafe {
        let _ = WinHttpSetTimeouts(handle, resolve, connect, send, receive);
    }
    if !local
        && !set_option(&session, WINHTTP_OPTION_DECOMPRESSION, WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE)
    {
        mactatus_core::log::error("http", "WinHTTP 압축 옵션을 켜지 못했어요.");
    }
    Some(session)
}

fn set_option(handle: &Internet, option: u32, value: u32) -> bool {
    let bytes = value.to_ne_bytes();
    unsafe { WinHttpSetOption(Some(handle.0.cast_const()), option, Some(&bytes)).is_ok() }
}

fn valid_header(name: &str, value: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        && value.bytes().all(|b| b == b'\t' || !b.is_ascii_control())
}

fn send_once(
    session: &Internet,
    method: &str,
    parts: &UrlParts<'_>,
    headers: &[(&str, &str)],
    body: Option<(&str, &[u8])>,
    local: bool,
) -> Result<Response, NetError> {
    // IPv6 주소는 대괄호째 넘긴다([::1])
    let host = wide(parts.host);
    let connection = Internet(unsafe { WinHttpConnect(session.0, PCWSTR(host.as_ptr()), parts.port, 0) });
    if connection.0.is_null() {
        return Err(last_error());
    }
    let verb = wide(method);
    let path = wide(&parts.path);
    let flags = if parts.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
    let request = Internet(unsafe {
        WinHttpOpenRequest(connection.0, PCWSTR(verb.as_ptr()), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags)
    });
    if request.0.is_null() {
        return Err(last_error());
    }
    // 쿠키·리디렉션 차단을 켜지 못하면 토큰이 새어나갈 수 있어 요청을 강행하지 않는다.
    if !set_option(&request, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES)
        || !set_option(&request, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER) {
        return Err(NetError::Other);
    }
    if local && parts.secure {
        // 로컬 서버의 자체 서명 인증서(루프백 주소인지는 부른 쪽에서 확인했다)
        let ignore = SECURITY_FLAG_IGNORE_UNKNOWN_CA
            | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
            | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID
            | SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE;
        if !set_option(&request, WINHTTP_OPTION_SECURITY_FLAGS, ignore) {
            return Err(NetError::Other);
        }
    }

    let mut header_text = String::new();
    for (name, value) in headers {
        if !valid_header(name, value) {
            return Err(NetError::Other);
        }
        header_text.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some((content_type, _)) = body {
        if !valid_header("Content-Type", content_type) { return Err(NetError::Other); }
        header_text.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    if !header_text.is_empty() {
        let units: Vec<u16> = header_text.encode_utf16().collect();
        unsafe { WinHttpAddRequestHeaders(request.0, &units, WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE) }.map_err(net_error)?;
    }

    let (data, length) = match body {
        Some((_, bytes)) => (Some(bytes.as_ptr().cast::<c_void>()), u32::try_from(bytes.len()).map_err(|_| NetError::Other)?),
        None => (None, 0),
    };
    unsafe { WinHttpSendRequest(request.0, None, data, length, length, 0) }.map_err(net_error)?;
    unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }.map_err(net_error)?;

    let mut status = 0u32;
    let mut size = 4u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
    }
    .map_err(net_error)?;

    let mut received = Vec::new();
    loop {
        let mut available = 0u32;
        unsafe { WinHttpQueryDataAvailable(request.0, &mut available) }.map_err(net_error)?;
        if available == 0 {
            break;
        }
        let start = received.len();
        if start + available as usize > MAX_BODY {
            return Err(NetError::Other);
        }
        received.resize(start + available as usize, 0);
        let mut read = 0u32;
        unsafe { WinHttpReadData(request.0, received[start..].as_mut_ptr().cast(), available, &mut read) }.map_err(net_error)?;
        received.truncate(start + read as usize);
        if read == 0 {
            break;
        }
    }
    Ok(Response { status: u16::try_from(status).unwrap_or(0), body: received })
}

fn last_error() -> NetError {
    net_error(windows::core::Error::from_win32())
}

/// WinHTTP 오류 번호 → 화면 문구용 분류.
fn net_error(error: windows::core::Error) -> NetError {
    let code = error.code().0 as u32;
    let win32 = if code & 0xFFFF_0000 == 0x8007_0000 { code & 0xFFFF } else { code };
    match win32 {
        12002 => NetError::Timeout,
        12007 => NetError::NameResolution,
        12029 => NetError::Connection,
        // 연결이 비정상적으로 끊김, 서버 응답이 이상함
        12030 | 12152 => NetError::ResponseEnded,
        // 인증서·보안 채널
        12037 | 12038 | 12044 | 12045 | 12057 | 12157 | 12169 | 12170 | 12175 | 12179 => NetError::Secure,
        _ => NetError::Other,
    }
}

/// 인터넷으로 가는 경로가 있는지(라우팅 표만 본다. 실제로 보내지는 않는다).
fn is_online() -> bool {
    let mut index = 0u32;
    unsafe { GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut index) == 0 }
}

#[test]
fn checks_headers_and_transport() {
    assert!(valid_header("X-Client-Id", "abc 123"));
    assert!(!valid_header("Name:", "x"));
    assert!(!valid_header("Name", "x\r\nOther: y"));
    assert!(!valid_header("Name", "a\0b"));
    assert!(split_url_secure("http://example.com").is_none());
    assert!(split_url_secure("https://example.com").is_some());
}

#[test]
fn local_requests_do_not_follow_redirects() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let destination = url.clone();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut data = [0; 4096];
        let mut used = 0;
        while !data[..used].windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut data[used..]).unwrap();
            assert!(n > 0);
            used += n;
        }
        write!(stream, "HTTP/1.1 302 Found\r\nLocation: {destination}other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    let response = post_local(&url, &[], "").unwrap();
    assert_eq!(response.status, 302);
    server.join().unwrap();
}

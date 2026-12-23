//! 네트워크 오류를 화면 문구로 바꾸는 규칙(앱이 WinHTTP 오류 번호를 [`NetError`]로 나눠 넘긴다).

use crate::i18n::Message;
use crate::msg;

/// 요청이 실패한 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetError {
    /// 시간 초과
    Timeout,
    /// 주소(DNS)를 찾지 못함
    NameResolution,
    /// 연결하지 못함
    Connection,
    /// 받는 도중 끊김
    ResponseEnded,
    /// 보안 연결(TLS) 실패
    Secure,
    Other,
}

/// 잠깐 기다렸다 다시 하면 될 만한 오류.
pub fn is_transient(error: NetError) -> bool {
    matches!(error, NetError::Timeout | NetError::NameResolution | NetError::Connection | NetError::ResponseEnded)
}

/// 화면에 보여줄 문구. `online`은 이 PC가 네트워크에 연결돼 있는지.
pub fn friendly_message(error: NetError, host: &str, online: bool) -> Message {
    match error {
        NetError::Timeout => msg!("{host} 응답이 늦어요(시간 초과).", host),
        NetError::NameResolution | NetError::Connection if !online => msg!("인터넷에 연결돼 있지 않아요."),
        NetError::NameResolution => msg!("{host} 주소를 찾지 못했어요.", host),
        NetError::ResponseEnded => msg!("연결이 중간에 끊겼어요."),
        NetError::Secure => msg!("{host}와 보안 연결을 맺지 못했어요.", host),
        NetError::Connection | NetError::Other => msg!("{host}에 연결하지 못했어요.", host),
    }
}

/// URL의 호스트(대괄호 IPv6 포함, 포트 제외). `https://[::1]:58653/x` → `[::1]`.
pub fn url_host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        return Some(&authority[..=end]);
    }
    let host = authority.split(':').next()?;
    (!host.is_empty()).then_some(host)
}

/// WinHTTP에 넘길 주소 조각.
#[derive(Debug, PartialEq, Eq)]
pub struct UrlParts<'a> {
    pub secure: bool,
    /// 호스트(IPv6는 대괄호 포함)
    pub host: &'a str,
    pub port: u16,
    /// 경로와 쿼리(`#` 뒤는 뺀다). 없으면 "/"
    pub path: String,
}

/// `http(s)://호스트[:포트]/경로?쿼리`를 나눈다. 다른 방식이나 사용자 정보(`user@`)가 든 주소는 받지 않는다.
pub fn split_url(url: &str) -> Option<UrlParts<'_>> {
    let (scheme, rest) = url.split_once("://")?;
    let secure = if scheme.eq_ignore_ascii_case("https") {
        true
    } else if scheme.eq_ignore_ascii_case("http") {
        false
    } else {
        return None;
    };
    let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    if authority.contains('@') {
        return None;
    }
    let (host, port) = if authority.starts_with('[') {
        let close = authority.find(']')?;
        let port = match &authority[close + 1..] {
            "" => None,
            after => Some(after.strip_prefix(':')?.parse::<u16>().ok()?),
        };
        (&authority[..=close], port)
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port.parse::<u16>().ok()?)),
            None => (authority, None),
        }
    };
    let port = port.unwrap_or(if secure { 443 } else { 80 });
    if host.is_empty() || port == 0 {
        return None;
    }
    let path = path.split('#').next().unwrap_or("");
    let path = if path.starts_with('/') { path.to_owned() } else { format!("/{path}") };
    Some(UrlParts { secure, host, port, path })
}

/// `application/x-www-form-urlencoded` 본문(.NET `FormUrlEncodedContent`와 같게 공백은 `+`).
pub fn form_body(pairs: &[(&str, &str)]) -> String {
    let escape = |text: &str| {
        let mut out = String::with_capacity(text.len());
        for byte in text.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(char::from(byte)),
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    };
    pairs.iter().map(|(key, value)| format!("{}={}", escape(key), escape(value))).collect::<Vec<_>>().join("&")
}

/// 루프백 주소인지(`localhost`, `127.x.x.x`, `[::1]`). 인증서 검사를 끈 로컬 요청은 여기로만 보낸다.
pub fn is_loopback_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if host == "localhost" || host == "[::1]" {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts[0] == "127" && parts.iter().all(|part| part.parse::<u8>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_messages() {
        let message = |error, host, online| friendly_message(error, host, online).to_string();
        assert_eq!(message(NetError::Timeout, "api.anthropic.com", true), "api.anthropic.com 응답이 늦어요(시간 초과).");
        assert_eq!(message(NetError::NameResolution, "x", false), "인터넷에 연결돼 있지 않아요.");
        assert_eq!(message(NetError::NameResolution, "x", true), "x 주소를 찾지 못했어요.");
        assert_eq!(message(NetError::Secure, "x", false), "x와 보안 연결을 맺지 못했어요.");
    }

    #[test]
    fn transient_errors_are_retried() {
        assert!(is_transient(NetError::Timeout), "시간 초과");
        assert!(is_transient(NetError::ResponseEnded), "끊김");
        assert!(!is_transient(NetError::Secure), "보안 연결");
    }

    #[test]
    fn local_requests_stay_on_loopback() {
        assert_eq!(url_host("https://127.0.0.1:58653/exa.x/Method"), Some("127.0.0.1"));
        assert_eq!(url_host("http://[::1]:58654/x"), Some("[::1]"));
        assert_eq!(url_host("https://user@example.com/x"), Some("example.com"));
        assert!(url_host("https://127.0.0.1:1/x").is_some_and(is_loopback_host));
        assert!(url_host("http://[::1]:1/x").is_some_and(is_loopback_host));
        assert!(!url_host("https://example.com/x").is_some_and(is_loopback_host));
        assert!(!is_loopback_host("127.0.0.1.example.com"));
        assert!(!is_loopback_host("128.0.0.1"));
    }

    #[test]
    fn urls_split_for_winhttp() {
        let parts = split_url("https://api.anthropic.com/api/oauth/usage").unwrap();
        assert_eq!((parts.secure, parts.host, parts.port, parts.path.as_str()), (true, "api.anthropic.com", 443, "/api/oauth/usage"));
        let parts = split_url("http://[::1]:58654/exa.x/Get?a=b#frag").unwrap();
        assert_eq!((parts.secure, parts.host, parts.port, parts.path.as_str()), (false, "[::1]", 58654, "/exa.x/Get?a=b"));
        let parts = split_url("https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist").unwrap();
        assert_eq!(parts.path, "/v1internal:loadCodeAssist", "경로 안의 콜론");
        assert_eq!(split_url("https://example.com").unwrap().path, "/", "경로 없음");
        assert_eq!(split_url("https://example.com?x=1").unwrap().path, "/?x=1");
        assert!(split_url("ftp://example.com/").is_none(), "다른 방식");
        assert!(split_url("https://user@example.com/").is_none(), "사용자 정보");
        assert!(split_url("https://example.com:99999/").is_none(), "포트 범위");
        assert!(split_url("https://:443/").is_none(), "호스트 없음");
    }

    #[test]
    fn form_bodies_are_percent_encoded() {
        assert_eq!(form_body(&[("grant_type", "refresh_token"), ("a b", "x/y+z=~")]), "grant_type=refresh_token&a+b=x%2Fy%2Bz%3D~");
        assert_eq!(form_body(&[("k", "가")]), "k=%EA%B0%80", "UTF-8");
    }
}

//! 무작위 ID(UUID 버전 4). 파일 이름·목록 항목을 가르는 데만 쓰고 보안 용도로는 쓰지 않는다.
//! 표준 라이브러리의 `RandomState`(운영체제 난수로 시작하는 해시 키)로 만든다.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Uuid(pub u128);

impl Uuid {
    pub fn new_v4() -> Uuid {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let state = RandomState::new();
        let half = |salt: u64| {
            let mut hasher = state.build_hasher();
            hasher.write_u64(salt);
            hasher.write_u64(count);
            hasher.write_u128(nanos);
            hasher.finish()
        };
        let value = (u128::from(half(0x6d61_6374)) << 64) | u128::from(half(0x6174_7573));
        // 버전 4, 변형 10xx
        Uuid((value & !(0xF << 76) | (0x4 << 76)) & !(0x3 << 62) | (0x2 << 62))
    }

    /// "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"(하이픈이 없거나 중괄호로 감싼 것도 받는다).
    pub fn parse(text: &str) -> Option<Uuid> {
        let digits: String = text.trim().trim_start_matches('{').trim_end_matches('}').chars().filter(|c| *c != '-').collect();
        if digits.len() != 32 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u128::from_str_radix(&digits, 16).ok().map(Uuid)
    }

    /// 하이픈 없는 32자리(.NET `Guid.ToString("N")`).
    pub fn simple(&self) -> String {
        format!("{:032x}", self.0)
    }
}

impl std::fmt::Display for Uuid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = self.simple();
        write!(f, "{}-{}-{}-{}-{}", &text[..8], &text[8..12], &text[12..16], &text[16..20], &text[20..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_and_formatted() {
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        assert_ne!(first, second);
        let text = first.to_string();
        assert_eq!(text.len(), 36);
        assert_eq!(&text[14..15], "4", "버전 4");
        assert!(matches!(&text[19..20], "8" | "9" | "a" | "b"), "변형");
        assert_eq!(Uuid::parse(&text), Some(first));
        assert_eq!(Uuid::parse(&first.simple()), Some(first));
        assert_eq!(Uuid::parse("{E2FCC7C1-3BFC-5A0B-B2B0-72E769D1CB7E}").unwrap().simple(), "e2fcc7c13bfc5a0bb2b072e769d1cb7e");
        assert_eq!(Uuid::parse("xyz"), None);
    }
}

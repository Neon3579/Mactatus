//! 단축키("Ctrl+Alt+I" 같은 글자 ↔ 보조 키 + 가상 키 번호). 가상 키 번호는 Windows의 VK_* 값이다.

/// 보조 키와 키 하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// 가상 키 번호(VK_*)
    pub key: u16,
}

/// 이름이 있는 키(글자·숫자·F1~F24 말고).
const NAMED: [(u16, &str); 16] = [
    (0x20, "Space"),
    (0x0D, "Enter"),
    (0x09, "Tab"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x24, "Home"),
    (0x23, "End"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0xC0, "`"),
    (0xBC, ","),
    (0xBE, "."),
];

impl Hotkey {
    /// 기본값: Ctrl+Alt+I(Island)
    pub const DEFAULT: Hotkey = Hotkey { ctrl: true, alt: true, shift: false, win: false, key: b'I' as u16 };

    /// 이 키를 단축키로 쓸 수 있는지(보조 키 하나 이상 + 이름을 아는 키).
    pub fn is_valid(&self) -> bool {
        (self.ctrl || self.alt || self.win || (self.shift && is_function_key(self.key))) && key_name(self.key).is_some()
    }

    pub fn parse(text: &str) -> Option<Hotkey> {
        let mut hotkey = Hotkey { ctrl: false, alt: false, shift: false, win: false, key: 0 };
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => hotkey.ctrl = true,
                "alt" => hotkey.alt = true,
                "shift" => hotkey.shift = true,
                "win" | "windows" => hotkey.win = true,
                _ if hotkey.key == 0 => hotkey.key = key_from_name(part)?,
                _ => return None,
            }
        }
        hotkey.is_valid().then_some(hotkey)
    }
}

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts: Vec<String> = Vec::new();
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")] {
            if on {
                parts.push(name.to_owned());
            }
        }
        parts.push(key_name(self.key).unwrap_or_else(|| "?".to_owned()));
        f.write_str(&parts.join("+"))
    }
}

fn is_function_key(key: u16) -> bool {
    (0x70..=0x87).contains(&key)
}

/// 화면에 보일 키 이름("I", "F5", "Space").
pub fn key_name(key: u16) -> Option<String> {
    match key {
        0x30..=0x39 | 0x41..=0x5A => Some(char::from(key as u8).to_string()),
        _ if is_function_key(key) => Some(format!("F{}", key - 0x6F)),
        _ => NAMED.iter().find(|(code, _)| *code == key).map(|(_, name)| (*name).to_owned()),
    }
}

fn key_from_name(name: &str) -> Option<u16> {
    let upper = name.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    if bytes.len() == 1 && (bytes[0].is_ascii_uppercase() || bytes[0].is_ascii_digit()) {
        return Some(u16::from(bytes[0]));
    }
    if let Some(number) = upper.strip_prefix('F').and_then(|rest| rest.parse::<u16>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(0x6F + number);
    }
    NAMED.iter().find(|(_, known)| known.eq_ignore_ascii_case(name)).map(|(code, _)| *code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        assert_eq!(Hotkey::parse("Ctrl+Alt+I"), Some(Hotkey::DEFAULT));
        assert_eq!(Hotkey::DEFAULT.to_string(), "Ctrl+Alt+I");
        let f5 = Hotkey::parse("shift + f5").unwrap();
        assert_eq!((f5.shift, f5.key), (true, 0x74), "대소문자·띄어쓰기 무시");
        assert_eq!(f5.to_string(), "Shift+F5");
        let space = Hotkey::parse("Win+Alt+Space").unwrap();
        assert_eq!(space.to_string(), "Alt+Win+Space", "정해진 순서로 씀");
        assert_eq!(Hotkey::parse(&space.to_string()), Some(space), "쓴 것을 다시 읽음");
    }

    #[test]
    fn rejects_unusable_keys() {
        assert_eq!(Hotkey::parse("I"), None, "보조 키 없음");
        assert_eq!(Hotkey::parse("Shift+I"), None, "Shift만으로는 글자 키를 못 씀");
        assert_eq!(Hotkey::parse("Ctrl+Alt"), None, "키 없음");
        assert_eq!(Hotkey::parse("Ctrl+I+J"), None, "키 두 개");
        assert_eq!(Hotkey::parse("Ctrl+Sparkle"), None, "모르는 키");
        assert_eq!(Hotkey::parse("Ctrl+F25"), None, "F24까지");
    }
}

//! 연결된 블루투스 기기(이름·종류·배터리 표시 규칙).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BluetoothKind {
    Headphones,
    Speaker,
    Keyboard,
    Mouse,
    Gamepad,
    Phone,
    Computer,
    Other,
}

/// 연결된 블루투스 기기 한 대.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub address: u64,
    pub name: String,
    pub kind: BluetoothKind,
    /// 배터리(1~100). 모르면 `None`
    pub battery: Option<u8>,
}

impl BluetoothDevice {
    /// 미니 알림용 짧은 이름: "홍길동의 Galaxy Buds3 Pro" · "Kim's AirPods" → "Galaxy Buds3 Pro" · "AirPods".
    pub fn short_name(&self) -> &str {
        for marker in ["의 ", "’s ", "'s ", "の", "的"] {
            if let Some(index) = self.name.rfind(marker) {
                let rest = self.name[index + marker.len()..].trim();
                if !rest.is_empty() {
                    return rest;
                }
            }
        }
        &self.name
    }

    /// 주소 문자열(AA:BB:CC:DD:EE:FF).
    pub fn address_text(&self) -> String {
        format_address(self.address)
    }
}

pub fn format_address(address: u64) -> String {
    (0..6).map(|index| format!("{:02X}", (address >> (8 * (5 - index))) & 0xFF)).collect::<Vec<_>>().join(":")
}

/// 블루투스 기기 분류 번호(Class of Device)와 이름으로 종류를 정한다.
/// 분류 번호: 2~7비트 세부 분류, 8~12비트 큰 분류(0x04 오디오, 0x05 주변기기, 0x02 전화, 0x01 컴퓨터).
pub fn kind_from(class_of_device: u32, name: &str) -> BluetoothKind {
    let lower = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if has(&["buds", "airpods", "headphone", "headset"]) {
        return BluetoothKind::Headphones;
    }
    if has(&["keyboard", "키보드", "キーボード", "键盘"]) {
        return BluetoothKind::Keyboard;
    }
    if has(&["mouse", "마우스", "マウス", "鼠标", "trackpad"]) {
        return BluetoothKind::Mouse;
    }
    if has(&["controller", "gamepad"]) {
        return BluetoothKind::Gamepad;
    }
    let major = (class_of_device >> 8) & 0x1F;
    let minor = (class_of_device >> 2) & 0x3F;
    match major {
        0x04 if matches!(minor, 0x05 | 0x07) => BluetoothKind::Speaker,
        0x04 => BluetoothKind::Headphones,
        0x05 if minor & 0x10 != 0 => BluetoothKind::Keyboard,
        0x05 if minor & 0x20 != 0 => BluetoothKind::Mouse,
        0x05 => BluetoothKind::Gamepad,
        0x02 => BluetoothKind::Phone,
        0x01 => BluetoothKind::Computer,
        _ => BluetoothKind::Other,
    }
}

/// 배터리 값으로 쓸 수 있는지(0은 "모름"으로 본다).
pub fn valid_battery(value: Option<i32>) -> Option<u8> {
    value.filter(|value| (1..=100).contains(value)).and_then(|value| u8::try_from(value).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_kinds() {
        let device = |name: &str| BluetoothDevice { address: 1, name: name.to_owned(), kind: BluetoothKind::Headphones, battery: None };
        assert_eq!(device("홍길동의 Galaxy Buds3 Pro").short_name(), "Galaxy Buds3 Pro", "한국어 이름");
        assert_eq!(device("Kim's AirPods").short_name(), "AirPods", "영어 이름");
        assert_eq!(device("Kim’s AirPods Pro").short_name(), "AirPods Pro", "둥근 따옴표");
        assert_eq!(device("太郎のGalaxy Buds3 Pro").short_name(), "Galaxy Buds3 Pro", "일본어 이름");
        assert_eq!(device("小明的 AirPods").short_name(), "AirPods", "중국어 이름");
        assert_eq!(device("WH-1000XM5").short_name(), "WH-1000XM5", "그대로");
        assert_eq!(device("홍길동의 ").short_name(), "홍길동의 ", "뒤가 비면 그대로");
        assert_eq!(format_address(0xAABB_CCDD_EEFF), "AA:BB:CC:DD:EE:FF", "주소");
        assert_eq!(device("x").address_text(), "00:00:00:00:00:01");
        // 0x240404: 오디오(0x04) · 착용형 헤드셋(0x01)
        assert_eq!(kind_from(0x24_0404, "Unknown"), BluetoothKind::Headphones, "헤드셋");
        assert_eq!(kind_from(0x24_0414, "Box"), BluetoothKind::Speaker, "스피커(0x05)");
        assert_eq!(kind_from(0x00_0540, "K380"), BluetoothKind::Keyboard, "키보드");
        assert_eq!(kind_from(0x00_0580, "M720"), BluetoothKind::Mouse, "마우스");
        assert_eq!(kind_from(0x00_0508, "Pad"), BluetoothKind::Gamepad, "게임패드");
        assert_eq!(kind_from(0x5A_020C, "Phone"), BluetoothKind::Phone, "전화");
        assert_eq!(kind_from(0, "Galaxy Buds2"), BluetoothKind::Headphones, "이름으로");
        assert_eq!(kind_from(0, "MX Keys 키보드"), BluetoothKind::Keyboard, "한글 이름으로");
        assert_eq!(kind_from(0, "ワイヤレスマウス"), BluetoothKind::Mouse, "일본어 이름으로");
        assert_eq!(kind_from(0, "蓝牙键盘"), BluetoothKind::Keyboard, "중국어 이름으로");
        assert_eq!(kind_from(0, "Thing"), BluetoothKind::Other, "모름");
        assert_eq!(valid_battery(Some(0)), None, "0은 모름");
        assert_eq!(valid_battery(Some(101)), None, "범위 밖");
        assert_eq!(valid_battery(Some(55)), Some(55), "배터리");
        assert_eq!(valid_battery(None), None);
    }
}

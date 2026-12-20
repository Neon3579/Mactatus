//! Windows 표기(탐색기·작업 관리자처럼 바이트는 1024 기준, 네트워크는 비트 단위).

use crate::fmt::{fixed, round_away};

const KIBI: f64 = 1024.0;
const MEBI: f64 = KIBI * 1024.0;
const GIBI: f64 = MEBI * 1024.0;
const TEBI: f64 = GIBI * 1024.0;

/// 메모리: "8.0 GB", "16 GB", "512 MB".
pub fn memory(bytes: u64) -> String {
    let gb = bytes as f64 / GIBI;
    if gb >= 1.0 {
        return format!("{} GB", fixed(gb, if gb >= 10.0 { 0 } else { 1 }));
    }
    format!("{} MB", fixed(bytes as f64 / MEBI, 0))
}

/// 저장 공간: 탐색기처럼 1024 기준, 유효 숫자 3자리에서 버림("476 GB", "1.81 TB", "15.9 GB").
pub fn storage(bytes: u64) -> String {
    let value = bytes as f64;
    let (value, unit) = if value >= 1000.0 * GIBI {
        (value / TEBI, "TB")
    } else if value >= 1000.0 * MEBI {
        (value / GIBI, "GB")
    } else if value >= 1000.0 * KIBI {
        (value / MEBI, "MB")
    } else {
        (value / KIBI, "KB")
    };
    let digits = if value >= 100.0 {
        0
    } else if value >= 10.0 {
        1
    } else {
        2
    };
    let scale = 10f64.powi(digits as i32);
    let truncated = (value * scale + 1e-9).floor() / scale;
    format!("{truncated:.digits$} {unit}")
}

/// 디스크 속도: "1.2 MB/s", "340 KB/s", "0 KB/s".
pub fn rate(bytes_per_second: f64) -> String {
    let value = bytes_per_second.max(0.0);
    if value >= GIBI {
        format!("{} GB/s", fixed(value / GIBI, 1))
    } else if value >= MEBI {
        format!("{} MB/s", fixed(value / MEBI, if value >= 100.0 * MEBI { 0 } else { 1 }))
    } else {
        format!("{} KB/s", fixed(value / KIBI, 0))
    }
}

/// 네트워크 속도(초당 바이트를 받아 비트로): "8.4 Mbps", "120 Kbps", "0 Kbps".
pub fn bit_rate(bytes_per_second: f64) -> String {
    let bits = bytes_per_second.max(0.0) * 8.0;
    if bits >= 1e9 {
        format!("{} Gbps", fixed(bits / 1e9, 1))
    } else if bits >= 1e6 {
        format!("{} Mbps", fixed(bits / 1e6, if bits >= 1e8 { 0 } else { 1 }))
    } else {
        format!("{} Kbps", fixed(bits / 1e3, 0))
    }
}

/// 0~1 → "37%".
pub fn percent(fraction: f64) -> String {
    format!("{}%", round_away(fraction * 100.0))
}

/// 분 → "2시간 54분", "45분".
pub fn duration(minutes: u32) -> String {
    let hours = minutes / 60;
    let rest = minutes % 60;
    match (hours, rest) {
        (0, _) => format!("{rest}분"),
        (_, 0) => format!("{hours}시간"),
        _ => format!("{hours}시간 {rest}분"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(memory(16 << 30), "16 GB");
        assert_eq!(memory(8_400_000_000), "7.8 GB");
        assert_eq!(memory(512 << 20), "512 MB");
        assert_eq!(storage(512_000_000_000), "476 GB", "탐색기처럼 1024 기준");
        assert_eq!(storage(2_000_000_000_000), "1.81 TB");
        assert_eq!(storage(17_100_000_000), "15.9 GB");
        assert_eq!(storage(1000 << 30), "0.97 TB", "1000 GB부터 TB");
        assert_eq!(rate(1.2 * 1024.0 * 1024.0), "1.2 MB/s");
        assert_eq!(rate(340.0 * 1024.0), "340 KB/s");
        assert_eq!(rate(-5.0), "0 KB/s");
        assert_eq!(bit_rate(1_050_000.0), "8.4 Mbps");
        assert_eq!(bit_rate(15_000.0), "120 Kbps");
        assert_eq!(bit_rate(125_000_000.0), "1.0 Gbps");
        assert_eq!(percent(0.365), "37%");
        assert_eq!(duration(174), "2시간 54분");
        assert_eq!(duration(45), "45분");
        assert_eq!(duration(120), "2시간");
    }
}

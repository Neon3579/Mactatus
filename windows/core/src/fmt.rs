//! 숫자·경로 표기 도우미(C#판의 `ToString("0.0", InvariantCulture)`, `Path.GetFileName`과 같은 결과).

/// 소수점 아래 `digits`자리. 가운데 값은 0에서 먼 쪽으로 올린다(.NET 서식과 같음).
pub fn fixed(value: f64, digits: usize) -> String {
    let scale = 10f64.powi(digits as i32);
    let mut rounded = (value * scale).round() / scale;
    if rounded == 0.0 {
        // "-0.0"이 되지 않게
        rounded = 0.0;
    }
    format!("{rounded:.digits$}")
}

/// 0에서 먼 쪽으로 반올림한 정수(`Math.Round(x, MidpointRounding.AwayFromZero)`).
pub fn round_away(value: f64) -> i64 {
    value.round() as i64
}

/// 경로의 마지막 이름(`\`, `/`, `:` 뒤). 끝이 구분자면 빈 문자열.
pub fn file_name(path: &str) -> &str {
    path.rfind(['\\', '/', ':']).map_or(path, |index| &path[index + 1..])
}

/// 끝의 구분자를 떼고 고른 이름. 그래도 비면 경로 그대로(트레이·클립보드 목록의 이름).
pub fn display_name(path: &str) -> &str {
    let name = file_name(path.trim_end_matches(['\\', '/']));
    if name.is_empty() { path } else { name }
}

/// 확장자(점 포함, `Path.GetExtension`). 없으면 빈 문자열.
pub fn extension(path: &str) -> &str {
    let name = file_name(path);
    match name.rfind('.') {
        Some(index) if index + 1 < name.len() => &name[index..],
        _ => "",
    }
}

/// 확장자를 뗀 이름(`Path.GetFileNameWithoutExtension`).
pub fn stem(path: &str) -> &str {
    let name = file_name(path);
    match name.rfind('.') {
        Some(index) => &name[..index],
        None => name,
    }
}

/// 한 글자씩 대문자로 바꿔 비교할 때 쓰는 글자(.NET `OrdinalIgnoreCase`, Windows 파일 이름 비교와 비슷하게).
fn fold(character: char) -> char {
    let mut upper = character.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(single), None) => single,
        _ => character,
    }
}

/// 대소문자를 무시하고 같은지(경로·파일 이름 비교).
pub fn eq_ignore_case(left: &str, right: &str) -> bool {
    left.chars().map(fold).eq(right.chars().map(fold))
}

/// 대소문자를 무시하고 `prefix`로 시작하는지.
pub fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    let mut characters = text.chars().map(fold);
    prefix.chars().map(fold).all(|expected| characters.next() == Some(expected))
}

/// 끝이 `suffix`(ASCII, 대소문자 무시)면 그 앞부분.
pub fn strip_suffix_ignore_ascii_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let start = text.len().checked_sub(suffix.len())?;
    text.get(start..)?.eq_ignore_ascii_case(suffix).then(|| &text[..start])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_rounds_half_away_from_zero() {
        assert_eq!(fixed(2.25, 1), "2.3");
        assert_eq!(fixed(1.234_567, 1), "1.2");
        assert_eq!(fixed(9.999, 1), "10.0");
        assert_eq!(fixed(-0.04, 1), "0.0");
        assert_eq!(fixed(476.4, 0), "476");
        assert_eq!(round_away(36.5), 37);
        assert_eq!(round_away(81.5), 82);
    }

    #[test]
    fn path_names() {
        assert_eq!(file_name(r"C:\a\b.txt"), "b.txt");
        assert_eq!(file_name("C:"), "");
        assert_eq!(display_name(r"C:\x\folder\"), "folder");
        assert_eq!(display_name("C:"), "C:");
        assert_eq!(extension("movie.mp4.part"), ".part");
        assert_eq!(extension(r"C:\a.b\file"), "");
        assert_eq!(extension("name."), "");
        assert_eq!(stem("setup.exe.crdownload"), "setup.exe");
        assert_eq!(stem("Unconfirmed 958315.crdownload"), "Unconfirmed 958315");
    }

    #[test]
    fn compares_ignoring_case() {
        assert!(eq_ignore_case(r"c:\A.TXT", r"C:\a.txt"));
        assert!(!eq_ignore_case("Straße", "STRASSE"), "한 글자가 두 글자가 되는 경우는 다르게");
        assert!(!eq_ignore_case("a", "ab"));
        assert!(starts_with_ignore_case(r"C:\Users\A\Tray\Files\x", r"c:\users\a\tray\files\"));
        assert!(!starts_with_ignore_case(r"C:\Users", r"C:\Users\"));
        assert_eq!(strip_suffix_ignore_ascii_case("Spotify.EXE", ".exe"), Some("Spotify"));
        assert_eq!(strip_suffix_ignore_ascii_case("가나", ".exe"), None, "글자 경계가 아니어도 멈추지 않음");
        assert_eq!(strip_suffix_ignore_ascii_case("exe", ".exe"), None);
    }
}

//! 소스에 적은 글자와 번역표가 서로 맞는지 확인하는 테스트.
//!
//! 번역표에 없는 문장은 컴파일할 때 잡힌다. 여기서는 그 밖의 실수를 잡는다: 빠진 언어, 다른 언어가 섞인 칸,
//! 두 번 적은 줄, 아무 데서도 쓰지 않는 줄, `t!`로 감싸지 않아서 늘 한국어로 나오는 글자.

use std::collections::BTreeSet;
use std::path::Path;

use super::{Lang, Text, tables};

/// 이 호출 안의 한국어는 화면에 나오지 않는다(기록, 멈출 때의 이유, 스레드 이름).
const NOT_SHOWN: [&str; 7] = ["log::error", "log::info", "expect", "panic!", "assert!", "assert_eq!", "name"];

/// 화면에 보여주는 말이 아니라 자료로 쓰는 글자.
const DATA: [&str; 6] = ["의 ", "키보드", "마우스", "확인되지 않음 ", "가Ag", "[Mactatus/{area}] 오류: {message}"];

/// 소스에 적힌 문자열 하나.
#[derive(Debug, PartialEq, Eq)]
struct Literal {
    line: usize,
    text: String,
    /// 문자열을 감싼 호출의 이름. 바깥 것부터.
    calls: Vec<String>,
    /// 호출의 첫 번째 값인지
    first: bool,
    /// 바로 뒤에 붙은 `@ "자리"`
    place: String,
}

impl Literal {
    fn is_translated(&self) -> bool {
        self.first && self.calls.last().is_some_and(|call| ["t!", "msg!", "text!"].contains(&call.rsplit("::").next().unwrap_or(call)))
    }

    fn is_hidden(&self) -> bool {
        DATA.contains(&self.text.as_str()) || self.calls.iter().any(|call| NOT_SHOWN.iter().any(|name| call == name || call.ends_with(&format!("::{name}"))))
    }
}

/// 소스에 적힌 문자열을 모두 찾는다. 주석과 테스트 코드는 뺀다.
fn literals(source: &str) -> Vec<Literal> {
    let mut found: Vec<Literal> = Vec::new();
    let mut calls: Vec<String> = Vec::new();
    // 괄호 앞에 붙을 수 있는 이름, 마지막으로 읽은 글자(빈칸 제외)
    let (mut word, mut last) = (String::new(), ' ');
    // 테스트 코드를 건너뛰는 중이면 그 시작의 괄호 깊이
    let mut test: Option<usize> = None;
    let mut index = 0;
    while let Some(letter) = source[index..].chars().next() {
        let rest = &source[index..];
        let until = |end: &str| rest.find(end).map_or(rest.len(), |at| at + end.len());
        if rest.starts_with("//") {
            index += until("\n");
            continue;
        }
        if rest.starts_with("/*") {
            index += until("*/");
            continue;
        }
        if let Some(marker) = ["#[cfg(test)]", "#[test]"].into_iter().find(|marker| rest.starts_with(marker)) {
            test.get_or_insert(calls.len());
            index += marker.len();
            continue;
        }
        let hashes = rest.trim_start_matches('b').strip_prefix('r').map(|raw| raw.len() - raw.trim_start_matches('#').len());
        let raw = hashes.filter(|count| rest.trim_start_matches('b')[1 + count..].starts_with('"'));
        if letter == '"' || raw.is_some() {
            let (text, length) = match raw {
                Some(count) => {
                    let start = rest.find('"').unwrap_or_default() + 1;
                    let end = format!("\"{}", "#".repeat(count));
                    let length = rest[start..].find(&end).unwrap_or_default();
                    (rest[start..start + length].to_owned(), start + length + end.len())
                }
                None => unescaped(rest),
            };
            if test.is_none() {
                match found.last_mut().filter(|_| last == '@') {
                    Some(owner) => owner.place = text,
                    None => found.push(Literal { line: 1 + source[..index].matches('\n').count(), text, calls: calls.clone(), first: last == '(', place: String::new() }),
                }
            }
            (word, last) = (String::new(), '"');
            index += length;
            continue;
        }
        if letter == '\'' {
            // 글자 하나('가', '\n', '\u{b7}')인지 수명('a)인지
            let length = if rest[1..].starts_with('\\') { rest[3..].find('\'').map(|at| at + 4) } else { rest.char_indices().nth(2).filter(|(_, end)| *end == '\'').map(|(at, _)| at + 1) };
            (word, last) = (String::new(), '\'');
            index += length.unwrap_or(1);
            continue;
        }
        if letter.is_alphabetic() || letter == '_' {
            let length = rest.find(|next: char| !(next.is_alphanumeric() || next == '_' || next == ':')).unwrap_or(rest.len());
            word = rest[..length].to_owned();
            index += length;
            if source[index..].starts_with('!') && !source[index..].starts_with("!=") {
                word.push('!');
                index += 1;
            }
            last = 'a';
            continue;
        }
        match letter {
            '(' | '[' | '{' => calls.push(std::mem::take(&mut word)),
            ')' | ']' | '}' => {
                calls.pop();
                word.clear();
            }
            _ if letter.is_whitespace() => {}
            _ => word.clear(),
        }
        if matches!(letter, '}' | ';') && test == Some(calls.len()) {
            test = None;
        }
        if !letter.is_whitespace() {
            last = letter;
        }
        index += letter.len_utf8();
    }
    found
}

/// 큰따옴표로 시작하는 문자열의 실제 글자와 소스에서의 길이.
fn unescaped(source: &str) -> (String, usize) {
    let mut text = String::new();
    let mut letters = source.char_indices().skip(1);
    while let Some((at, letter)) = letters.next() {
        match letter {
            '"' => return (text, at + 1),
            '\\' => match letters.next().map(|(_, escape)| escape) {
                Some('n') => text.push('\n'),
                Some('u') => {
                    let code: String = letters.by_ref().map(|(_, digit)| digit).skip(1).take_while(|digit| *digit != '}').collect();
                    text.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                Some(other) => text.push(other),
                None => break,
            },
            _ => text.push(letter),
        }
    }
    (text, source.len())
}

/// 두 크레이트의 소스 파일(번역 코드 자신은 뺀다).
fn sources() -> Vec<(String, String)> {
    fn collect(folder: &Path, files: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(folder).expect("소스 폴더").flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name() != "i18n" {
                    collect(&path, files);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push((path.display().to_string().replace('\\', "/"), std::fs::read_to_string(&path).expect("소스 파일")));
            }
        }
    }
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect(&core.join("src"), &mut files);
    collect(&core.join("../app/src"), &mut files);
    files
}

fn rows() -> impl Iterator<Item = &'static Text> {
    tables::ALL.into_iter().flatten()
}

fn is_hangul(letter: char) -> bool {
    matches!(letter, '\u{ac00}'..='\u{d7a3}' | '\u{3131}'..='\u{318e}')
}

fn is_kana(letter: char) -> bool {
    // 가운뎃점(·는 다른 글자)과 긴소리표까지
    matches!(letter, '\u{3041}'..='\u{30ff}')
}

fn is_han(letter: char) -> bool {
    matches!(letter, '\u{4e00}'..='\u{9fff}')
}

/// 자리 표시의 이름들. `{count|item|items}`는 `count`.
fn slots(text: &str) -> BTreeSet<&str> {
    text.split('{').skip(1).map(|part| part.split(['|', '}']).next().unwrap_or_default()).collect()
}

#[test]
fn every_row_has_four_languages() {
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    for row in rows() {
        let mut check = |ok: bool, problem: &str| {
            if !ok {
                problems.push(format!("{problem}: {row:?}"));
            }
        };
        check(seen.insert((row.ko, row.place)), "두 번 적은 줄");
        for lang in Lang::ALL {
            let text = row.in_lang(lang);
            check(!text.trim().is_empty(), "빈 칸");
            check(slots(text) == slots(row.ko), "자리 표시 이름이 다름");
            check(lang == Lang::Ko || !text.contains(is_hangul), "한국어가 남음");
            // 복수형은 값에 따라 모양이 바뀌는 영어에만 쓴다
            check(lang == Lang::En || !text.contains('|'), "영어가 아닌데 복수형을 적음");
        }
        check(!row.en.contains(|letter| is_kana(letter) || is_han(letter)), "영어 칸에 다른 언어");
        check(!row.zh.contains(is_kana), "중국어 칸에 일본어");
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn every_row_is_used_and_no_text_is_left_in_korean() {
    let mut unused: BTreeSet<(String, String)> = rows().map(|row| (row.ko.to_owned(), row.place.to_owned())).collect();
    let mut left = Vec::new();
    for (path, source) in sources() {
        for literal in literals(&source) {
            if literal.is_translated() {
                unused.remove(&(literal.text, literal.place));
            } else if literal.text.contains(is_hangul) && !literal.is_hidden() && !path.ends_with("/snapshot.rs") {
                left.push(format!("{path}:{} {}", literal.line, literal.text));
            }
        }
    }
    assert!(left.is_empty(), "t!로 감싸지 않은 글자예요.\n{}", left.join("\n"));
    assert!(unused.is_empty(), "아무 데서도 쓰지 않는 번역이에요. {unused:#?}");
}

#[test]
fn literals_are_found_with_their_calls() {
    let source = r##"
        // "주석"
        fn draw<'a>(quote: char) -> &'a str { /* "주석" */
            log::error("app", &format!("기록 {quote}"));
            if quote != '"' { t!("고정" @ "분류") } else { crate::msg!("줄\n\u{b7}", name = "값") }
        }
        const RAW: &str = r#"그대로 "적은" \n"#;
        #[cfg(test)]
        mod tests { fn skipped() { let _ = "테스트"; } }
        static LAST: &str = "끝";
    "##;
    let found: Vec<_> = literals(source).into_iter().map(|literal| (literal.line, literal.is_translated(), literal.is_hidden(), literal.text, literal.place)).collect();
    let expected = [
        (4, false, true, "app", ""),
        (4, false, true, "기록 {quote}", ""),
        (5, true, false, "고정", "분류"),
        (5, true, false, "줄\n·", ""),
        (5, false, false, "값", ""),
        (7, false, false, "그대로 \"적은\" \\n", ""),
        (10, false, false, "끝", ""),
    ];
    assert_eq!(found, expected.map(|(line, translated, hidden, text, place)| (line, translated, hidden, text.to_owned(), place.to_owned())));
}

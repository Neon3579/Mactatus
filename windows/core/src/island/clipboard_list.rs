//! 클립보드와 스크린샷을 합친 목록. 원본 인덱스는 검색·정렬 뒤에도 유지한다.

use std::borrow::Cow;
use std::cmp::Reverse;

use super::clipboard::{ClipboardItem, ClipboardKind};
use crate::t;

pub struct Screenshot<'a> {
    pub name: &'a str,
    pub time: i64,
    pub hash: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Text,
    Link,
    Files,
    Image,
    Screenshot,
}

pub struct Row<'a> {
    pub index: usize,
    pub item: Option<&'a ClipboardItem>,
    pub kind: Kind,
    pub date: i64,
    pub pinned: bool,
    screenshot_name: Option<&'a str>,
}

impl<'a> Row<'a> {
    fn accepts(&self, filter: u8) -> bool {
        match filter {
            1 => matches!(self.kind, Kind::Image | Kind::Screenshot),
            2 => self.kind == Kind::Screenshot,
            3 => self.kind == Kind::Text,
            4 => self.kind == Kind::Link,
            5 => self.kind == Kind::Files,
            6 => self.pinned,
            _ => true,
        }
    }

    /// 화면에 표시할 행만 호출한다. 글과 파일 이름은 가능하면 그대로 빌린다.
    pub fn summary(&self) -> Cow<'a, str> {
        if let Some(name) = self.screenshot_name {
            return Cow::Borrowed(name);
        }
        match self.item {
            Some(item) if item.kind == ClipboardKind::Text => {
                let text = item.text.as_deref().unwrap_or_default().trim();
                let end = text.char_indices().nth(300).map_or(text.len(), |(i, _)| i);
                Cow::Borrowed(&text[..end])
            }
            Some(item) => Cow::Owned(item.summary()),
            None => Cow::Borrowed(""),
        }
    }
}

pub fn rows<'a>(
    items: &'a [ClipboardItem],
    screenshots: impl IntoIterator<Item = Screenshot<'a>>,
    search: &str,
    filter: u8,
) -> Vec<Row<'a>> {
    let query = search.trim().to_lowercase();
    let mut rows = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        if !item.matches_query(&query) {
            continue;
        }
        let kind = match item.kind {
            ClipboardKind::Image => Kind::Image,
            ClipboardKind::Files => Kind::Files,
            ClipboardKind::Text => {
                let text = item.text.as_deref().unwrap_or_default().trim_start();
                if text.starts_with("https://") || text.starts_with("http://") {
                    Kind::Link
                } else {
                    Kind::Text
                }
            }
        };
        rows.push(Row {
            index,
            item: Some(item),
            kind,
            date: item.date,
            pinned: item.is_pinned,
            screenshot_name: None,
        });
    }

    let all_shots = t!("스크린샷" @ "종류").to_lowercase().contains(&query);
    for (index, shot) in screenshots.into_iter().enumerate() {
        if !all_shots && !shot.name.to_lowercase().contains(&query) {
            continue;
        }
        // 같은 그림이 여럿이면 기존 목록처럼 고정 항목을 우선한다.
        let duplicate = shot.hash.and_then(|hash| {
            rows.iter_mut()
                .filter(|row| {
                    row.date.abs_diff(shot.time) < 10_000
                        && row.item.and_then(|item| item.image_hash.as_deref()) == Some(hash)
                })
                .min_by_key(|row| !row.pinned)
        });
        if let Some(row) = duplicate {
            row.kind = Kind::Screenshot;
            row.screenshot_name = Some(shot.name);
        } else {
            rows.push(Row {
                index,
                item: None,
                kind: Kind::Screenshot,
                date: shot.time,
                pinned: false,
                screenshot_name: Some(shot.name),
            });
        }
    }
    rows.retain(|row| row.accepts(filter));
    rows.sort_by_key(|row| (!row.pinned, Reverse(row.date)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_and_sort_keep_original_indices() {
        let items = [
            ClipboardItem::from_text(" https://example.org ", 90),
            ClipboardItem::from_text("Example", 50),
            ClipboardItem {
                is_pinned: true,
                ..ClipboardItem::from_text("example", 10)
            },
            ClipboardItem::from_text("EXAMPLE", 50),
        ];
        let indices = |filter| {
            rows(&items, [], " Example ", filter)
                .iter()
                .map(|row| row.index)
                .collect::<Vec<_>>()
        };
        assert_eq!(indices(0), [2, 0, 1, 3]);
        assert_eq!(indices(3), [2, 1, 3]);
        assert_eq!(indices(4), [0]);
        assert_eq!(indices(6), [2]);
    }

    #[test]
    fn duplicate_keeps_pinned_clipboard_target_within_ten_seconds() {
        let items = [
            ClipboardItem::from_image("a", "same", 0),
            ClipboardItem {
                is_pinned: true,
                ..ClipboardItem::from_image("b", "same", 0)
            },
        ];
        let shot = |time| Screenshot {
            name: "ABC.png",
            time,
            hash: Some("same"),
        };
        let merged = rows(&items, [shot(9_999)], "", 2);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].item.unwrap().id, items[1].id);
        assert_eq!(merged[0].summary(), "ABC.png");
        assert_eq!(rows(&items, [shot(10_000)], "", 1).len(), 3);
        let shots = rows(&items, [shot(1)], " abc ", 2);
        assert!(shots[0].item.is_none());
    }

    #[test]
    fn summary_borrows_up_to_300_unicode_characters() {
        let text = "한🙂".repeat(150);
        let items = [ClipboardItem::from_text(format!("  {text}끝  "), 0)];
        let result = rows(&items, [], "", 0);
        assert_eq!(result[0].summary(), text);
        assert!(matches!(result[0].summary(), Cow::Borrowed(_)));
    }
}

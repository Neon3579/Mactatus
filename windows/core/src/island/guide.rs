//! 사용 안내에 적을 말. 설정과 단축키 상태를 보고 지금 실제로 되는 방법만 적는다.

use crate::settings::Settings;
use crate::t;

/// 안내 한 줄.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// Segoe Fluent Icons 글리프
    pub glyph: char,
    pub title: String,
    pub detail: String,
}

const GLYPH_KEYBOARD: char = '\u{E765}';
const GLYPH_MOUSE: char = '\u{E962}';
const GLYPH_TASKBAR: char = '\u{E90E}';
const GLYPH_WINDOWS: char = '\u{E7C4}';
const GLYPH_CLIPBOARD: char = '\u{E77F}';

/// 여는 방법, 평소에 있는 자리, 처음부터 켜져 있는 클립보드 기록 순서. `hotkey_failed`는 단축키를 다른 앱이 쓰고 있을 때.
pub fn steps(settings: &Settings, hotkey_failed: bool) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut add = |glyph: char, title: &str, detail: &str| {
        steps.push(Step { glyph, title: title.to_owned(), detail: detail.to_owned() });
    };

    let hotkey = settings.island_hotkey;
    if hotkey_failed {
        add(
            GLYPH_KEYBOARD,
            t!("단축키를 다른 앱이 쓰고 있어요"),
            &t!("설정 → 다이나믹 아일랜드에서 {hotkey} 대신 쓸 키를 골라 주세요.", hotkey),
        );
    } else {
        add(GLYPH_KEYBOARD, &t!("{hotkey} 누르기", hotkey), t!("어떤 창을 쓰고 있어도 열려요. 한 번 더 누르면 접혀요."));
    }
    if settings.island_hotzone {
        add(GLYPH_MOUSE, t!("화면 맨 위 가운데에서 휠 내리기"), t!("요약이 내려와요. 요약을 누르면 펼쳐지고, 휠을 올리면 들어가요."));
    }
    let tabs = match (settings.usage_icon_enabled, settings.system_icon_enabled) {
        (true, true) => Some(t!("AI 사용량 탭과 시스템 탭이 바로 열려요. 아이콘이 안 보이면 숨겨진 아이콘(^)을 눌러 보세요.")),
        (true, false) => Some(t!("AI 사용량 탭이 바로 열려요. 아이콘이 안 보이면 숨겨진 아이콘(^)을 눌러 보세요.")),
        (false, true) => Some(t!("시스템 탭이 바로 열려요. 아이콘이 안 보이면 숨겨진 아이콘(^)을 눌러 보세요.")),
        (false, false) => None,
    };
    if let Some(tabs) = tabs {
        add(GLYPH_TASKBAR, t!("작업 표시줄 오른쪽의 아이콘 누르기"), tabs);
    }

    if settings.island_on_desktop {
        add(
            GLYPH_WINDOWS,
            t!("평소에는 다른 창 뒤에 있어요"),
            t!("창에 가려져 있다가 필요할 때만 잠깐 앞으로 나와요. 늘 보이게 하려면 설정 → 다이나믹 아일랜드에서 \"바탕화면에 두기\"를 끄세요."),
        );
    } else {
        add(GLYPH_WINDOWS, t!("늘 다른 창 위에 있어요"), t!("창 뒤로 보내려면 설정 → 다이나믹 아일랜드에서 \"바탕화면에 두기\"를 켜세요."));
    }
    if settings.clipboard_enabled {
        add(
            GLYPH_CLIPBOARD,
            t!("클립보드 기록이 켜져 있어요"),
            t!("복사한 글·그림·파일을 이 PC에만 암호화해서 저장해요. 설정 → 클립보드에서 끌 수 있어요."),
        );
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey::Hotkey;
    use crate::i18n::{Lang, with_lang};
    use crate::settings_ui::{self, Environment, Item, Page, RowId};

    fn text(settings: &Settings, hotkey_failed: bool) -> String {
        steps(settings, hotkey_failed).iter().map(|step| format!("{}\n{}\n", step.title, step.detail)).collect()
    }

    #[test]
    fn tells_every_way_that_works_by_default() {
        let steps = steps(&Settings::default(), false);
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[0].title, "Ctrl+Alt+I 누르기");
        assert!(steps.iter().all(|step| !step.title.is_empty() && !step.detail.is_empty()));
    }

    #[test]
    fn follows_the_settings() {
        let changed = Settings {
            island_hotkey: Hotkey::parse("Win+Shift+F9").unwrap(),
            island_hotzone: false,
            usage_icon_enabled: false,
            island_on_desktop: false,
            clipboard_enabled: false,
            ..Settings::default()
        };
        let shown = text(&changed, false);
        assert!(shown.contains("Shift+Win+F9 누르기"), "바꾼 단축키: {shown}");
        assert!(!shown.contains("휠"), "꺼 둔 상단 휠 호출은 적지 않음: {shown}");
        assert!(shown.contains("\n시스템 탭이") && !shown.contains("AI 사용량"), "보이는 아이콘만: {shown}");
        assert!(shown.contains("늘 다른 창 위에 있어요"), "{shown}");
        assert!(!shown.contains("클립보드"), "꺼 둔 기록은 적지 않음: {shown}");

        let no_icons = Settings { usage_icon_enabled: false, system_icon_enabled: false, ..Settings::default() };
        assert!(!text(&no_icons, false).contains("작업 표시줄"), "아이콘을 모두 껐으면 적지 않음");
    }

    #[test]
    fn a_taken_hotkey_is_not_offered() {
        let shown = text(&Settings::default(), true);
        assert!(!shown.contains("Ctrl+Alt+I 누르기"), "{shown}");
        assert!(shown.contains("Ctrl+Alt+I 대신"), "바꿀 곳을 알려 줌: {shown}");
    }

    /// 안내가 가리키는 설정 쪽과 항목 이름이 어느 언어에서나 설정 창에 그대로 있어야 한다.
    #[test]
    fn names_match_the_settings_window() {
        for lang in Lang::ALL {
            with_lang(lang, || {
                let shown = text(&Settings::default(), true);
                for page in [Page::Island, Page::Clipboard] {
                    assert!(shown.contains(&format!("→ {}", page.title())), "{lang:?} {page:?}: {shown}");
                }
                let rows = settings_ui::page(Page::Island, &Settings::default(), &Environment::default());
                let row = rows.iter().find_map(|item| if let Item::Row(row) = item { (row.id == RowId::OnDesktop).then_some(row) } else { None }).unwrap();
                let on_top = text(&Settings { island_on_desktop: false, ..Settings::default() }, false);
                for shown in [shown, on_top] {
                    assert!(shown.contains(&row.title), "{lang:?} {}: {shown}", row.title);
                }
            });
        }
    }
}

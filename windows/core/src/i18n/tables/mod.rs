//! 번역표. 한 줄에 한국어, 영어, 일본어, 중국어(간체) 순서로 적는다.
//!
//! - 화면 글자를 새로 쓰거나 고치면 네 언어를 함께 고친다. 빠진 언어, 쓰지 않는 줄, 두 번 적은 줄은 테스트가 잡는다.
//! - 같은 한국어를 자리마다 다르게 옮겨야 하면 `.at("자리")`를 붙인다.
//! - 설명에 나오는 메뉴·버튼·탭 이름은 화면에 보이는 이름과 똑같이 적는다.
//! - Windows에 있는 이름(작업 관리자, 휴지통 등)은 그 언어의 Windows에서 쓰는 이름을 따른다.

use super::Text;

mod app;
mod common;
mod island;
mod settings;
mod system;
mod usage;

pub static ALL: [&[Text]; 6] = [common::ROWS, usage::ROWS, system::ROWS, settings::ROWS, island::ROWS, app::ROWS];

//! 여러 곳에서 함께 쓰는 말: 시간의 길이, 기능 이름, 상태.

use super::super::{Text, text};

pub static ROWS: &[Text] = &[
    // 남은 시간·지난 시간
    text("{mins}분", "{mins} min", "{mins}分", "{mins} 分钟"),
    text("{hours}시간", "{hours} hr", "{hours}時間", "{hours} 小时"),
    text("{hours}시간 {mins}분", "{hours} hr {mins} min", "{hours}時間{mins}分", "{hours} 小时 {mins} 分钟"),
    text("{days}일", "{days} {days|day|days}", "{days}日", "{days} 天"),
    text("{days}일 {hours}시간", "{days} {days|day|days} {hours} hr", "{days}日{hours}時間", "{days} 天 {hours} 小时"),
    text("방금", "Just now", "たった今", "刚刚"),
    text("{minutes}분 전", "{minutes} min ago", "{minutes}分前", "{minutes} 分钟前"),
    text("{hours}시간 전", "{hours} hr ago", "{hours}時間前", "{hours} 小时前"),
    text("{days}일 전", "{days} {days|day|days} ago", "{days}日前", "{days} 天前"),

    // 기능 이름(설정 창과 아일랜드가 같은 이름을 쓴다)
    text("AI 사용량", "AI usage", "AI使用量", "AI 用量"),
    text("시스템", "System", "システム", "系统"),
    text("알림", "Notifications", "通知", "通知"),
    text("음악", "Music", "音楽", "音乐"),
    text("다운로드", "Downloads", "ダウンロード", "下载"),
    text("파일 트레이", "File tray", "ファイルトレイ", "文件暂存区"),
    text("스크린샷", "Screenshots", "スクリーンショット", "屏幕截图"),
    text("클립보드", "Clipboard", "クリップボード", "剪贴板"),
    text("블루투스", "Bluetooth", "Bluetooth", "蓝牙"),
    text("사용 안내", "Quick guide", "使い方", "使用指南"),
    text("다이나믹 아일랜드", "Dynamic Island", "Dynamic Island", "灵动岛"),
    text("설정 열기", "Open settings", "設定を開く", "打开设置"),
    text("설정", "Settings", "設定", "设置"),
    text("메모리", "Memory", "メモリ", "内存"),
    text("켬", "On", "オン", "开"),
    text("끔", "Off", "オフ", "关"),
    text("복사", "Copy", "コピー", "复制"),
    text("폴더에서 보기", "Show in folder", "フォルダーで表示", "在文件夹中显示"),
    text("지금 새로 고침", "Refresh now", "今すぐ更新", "立即刷新"),
];

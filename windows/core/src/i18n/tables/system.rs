//! 시스템 리소스: 지표 이름과 단위, 프로세서 코어.

use super::super::{Text, text};

pub static ROWS: &[Text] = &[
    text("논리 프로세서 {count}개", "{count} logical {count|processor|processors}", "論理プロセッサ{count}個", "{count} 个逻辑处理器"),
    text("효율 코어 {count}개", "{count} efficiency {count|core|cores}", "高効率コア{count}個", "{count} 个能效核心"),
    text("성능 코어 {count}개", "{count} performance {count|core|cores}", "高性能コア{count}個", "{count} 个性能核心"),
    text("코어 {count}개", "{count} {count|core|cores}", "コア{count}個", "{count} 个核心"),

    // 시스템 탭
    text("측정하는 중…", "Measuring…", "測定中…", "正在测量…"),
    text("사용 중 {percent}", "In use {percent}", "使用中 {percent}", "使用中 {percent}"),
    text("커밋됨 {size}", "Committed {size}", "コミット済み {size}", "已提交 {size}"),
    text("캐시됨 {size}", "Cached {size}", "キャッシュ済み {size}", "已缓存 {size}"),
    text("{size} 남음", "{size} free", "空き {size}", "剩余 {size}"),
    text("읽기 {read} · 쓰기 {write}", "Read {read} · Write {write}", "読み取り {read} · 書き込み {write}", "读取 {read} · 写入 {write}"),
    text("사용자 {user} · 시스템 {system}", "User {user} · System {system}", "ユーザー {user} · システム {system}", "用户 {user} · 系统 {system}"),
    text("작업 관리자 열기", "Open Task Manager", "タスク マネージャーを開く", "打开任务管理器"),
    text("로컬 디스크 ({letter})", "Local Disk ({letter})", "ローカル ディスク ({letter})", "本地磁盘 ({letter})"),
    text("메모리 {percent}", "Memory {percent}", "メモリ {percent}", "内存 {percent}"),

    // 배터리
    text("충전 중", "Charging", "充電中", "正在充电"),
    text("전원 연결됨", "Plugged in", "電源に接続", "已接通电源"),
    text("{time} 남음", "{time} left", "残り{time}", "剩余 {time}"),
    text("배터리 사용 중", "On battery", "バッテリー使用中", "正在使用电池"),
    text("{state} · 에너지 절약", "{state} · Energy saver", "{state} · 省エネ", "{state} · 节能模式"),
];

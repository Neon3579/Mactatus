//! 메뉴와 확인 창, 화면 그림(`--snapshot`)에 쓰는 예시.

use super::super::{Text, text};

pub static ROWS: &[Text] = &[
    // 알림 영역 아이콘과 아일랜드의 오른쪽 클릭 메뉴
    text("다이나믹 아일랜드 펼치기", "Expand the Dynamic Island", "Dynamic Islandを展開", "展开灵动岛"),
    text("설정…", "Settings…", "設定…", "设置…"),
    text("Mactatus 종료", "Quit Mactatus", "Mactatusを終了", "退出 Mactatus"),

    // 목록 항목의 오른쪽 클릭 메뉴
    text("편집", "Edit", "編集", "编辑"),
    text("휴지통으로 보내기", "Move to Recycle Bin", "ごみ箱に移動", "移到回收站"),
    text("트레이에서 빼기", "Remove from tray", "トレイから取り除く", "从暂存区移除"),
    text("고정", "Pin", "ピン留めする", "固定"),
    text("고정 해제", "Unpin", "ピン留めを外す", "取消固定"),
    text("원본 폴더에서 보기", "Show the original in its folder", "元のファイルをフォルダーで表示", "在文件夹中显示原文件"),
    text("기록에서 지우기", "Delete from history", "履歴から削除", "从历史记录中删除"),

    // 확인 창
    text(
        "클립보드 기록을 모두 지울까요? 고정한 항목도 지워지고 되돌릴 수 없어요.",
        "Clear all clipboard history? Pinned items will be deleted too, and this can't be undone.",
        "クリップボードの履歴をすべて消去しますか? ピン留めした項目も消去され、元に戻せません。",
        "要清除全部剪贴板历史记录吗？固定的项目也会被删除，并且无法撤消。",
    ),

    // 화면 그림의 예시 내용
    text("새 빌드를 확인할 수 있어요", "A new build is ready to check", "新しいビルドを確認できます", "可以查看新的构建版本了"),
    text(
        "요약 화면과 알림 미리보기를 확인해 주세요. 화면 상단 중앙에서 휠을 내린 뒤 요약을 클릭하면 상세 화면이 열립니다.",
        "Please check the summary and the notification preview. Scroll down at the top center of the screen, then click the summary to open the details.",
        "概要と通知のプレビューを確認してください。画面上端の中央でホイールを下に回し、概要をクリックすると詳しい画面が開きます。",
        "请查看摘要和通知预览。在屏幕顶部中央向下滚动，然后单击摘要即可打开详细画面。",
    ),
    text("회의록 2026-12-18.pdf", "Meeting notes 2026-12-18.pdf", "議事録 2026-12-18.pdf", "会议记录 2026-12-18.pdf"),
    text("회의록.pdf", "Meeting notes.pdf", "議事録.pdf", "会议记录.pdf"),
    text("사진.jpg", "Photo.jpg", "写真.jpg", "照片.jpg"),
    text("보고서 초안.docx", "Report draft.docx", "報告書の下書き.docx", "报告草稿.docx"),
    text("예산 2027.xlsx", "Budget 2027.xlsx", "予算 2027.xlsx", "预算 2027.xlsx"),
    text("로고.png", "Logo.png", "ロゴ.png", "徽标.png"),
    text("발표 자료.pptx", "Presentation.pptx", "発表資料.pptx", "演示文稿.pptx"),
    text("스크린샷 {index}.png", "Screenshot {index}.png", "スクリーンショット {index}.png", "屏幕截图 {index}.png"),
    text("홍길동의 Galaxy Buds3 Pro", "Alex's Galaxy Buds3 Pro", "太郎のGalaxy Buds3 Pro", "小明的 Galaxy Buds3 Pro"),
];

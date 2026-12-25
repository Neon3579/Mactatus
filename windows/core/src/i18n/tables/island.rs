//! 다이나믹 아일랜드: 사용 안내, 탭, 잠깐 알림.

use super::super::{Text, text};

pub static ROWS: &[Text] = &[
    // 사용 안내
    text(
        "단축키를 다른 앱이 쓰고 있어요",
        "Another app is using the shortcut",
        "ショートカットキーをほかのアプリが使っています",
        "快捷键已被其他应用占用",
    ),
    text(
        "설정 → 다이나믹 아일랜드에서 {hotkey} 대신 쓸 키를 골라 주세요.",
        "Choose keys to use instead of {hotkey} in Settings → Dynamic Island.",
        "設定 → Dynamic Islandで、{hotkey}の代わりに使うキーを選んでください。",
        "请在 设置 → 灵动岛 中选择代替 {hotkey} 的快捷键。",
    ),
    text("{hotkey} 누르기", "Press {hotkey}", "{hotkey}を押す", "按 {hotkey}"),
    text(
        "어떤 창을 쓰고 있어도 열려요. 한 번 더 누르면 접혀요.",
        "Opens no matter which window you're using. Press again to collapse it.",
        "どのウィンドウを使っていても開きます。もう一度押すと折りたたまれます。",
        "无论正在使用哪个窗口都能打开。再按一次即可收起。",
    ),
    text(
        "화면 맨 위 가운데에서 휠 내리기",
        "Scroll down at the top center of the screen",
        "画面上端の中央でホイールを下に回す",
        "在屏幕顶部中央向下滚动",
    ),
    text(
        "요약이 내려와요. 요약을 누르면 펼쳐지고, 휠을 올리면 들어가요.",
        "The summary drops down. Click it to expand, or scroll up to put it away.",
        "概要が下りてきます。クリックすると展開し、ホイールを上に回すと隠れます。",
        "摘要会滑下来。单击即可展开，向上滚动则收回。",
    ),
    text(
        "AI 사용량 탭과 시스템 탭이 바로 열려요. 아이콘이 안 보이면 숨겨진 아이콘(^)을 눌러 보세요.",
        "Opens the AI usage or System tab right away. If you don't see the icons, click Show hidden icons (^).",
        "「AI使用量」や「システム」タブがすぐに開きます。アイコンが見えないときは、隠れているインジケーター(^)をクリックしてください。",
        "可直接打开“AI 用量”或“系统”标签页。如果看不到图标，请点开隐藏的图标（^）。",
    ),
    text(
        "AI 사용량 탭이 바로 열려요. 아이콘이 안 보이면 숨겨진 아이콘(^)을 눌러 보세요.",
        "Opens the AI usage tab right away. If you don't see the icon, click Show hidden icons (^).",
        "「AI使用量」タブがすぐに開きます。アイコンが見えないときは、隠れているインジケーター(^)をクリックしてください。",
        "可直接打开“AI 用量”标签页。如果看不到图标，请点开隐藏的图标（^）。",
    ),
    text(
        "시스템 탭이 바로 열려요. 아이콘이 안 보이면 숨겨진 아이콘(^)을 눌러 보세요.",
        "Opens the System tab right away. If you don't see the icon, click Show hidden icons (^).",
        "「システム」タブがすぐに開きます。アイコンが見えないときは、隠れているインジケーター(^)をクリックしてください。",
        "可直接打开“系统”标签页。如果看不到图标，请点开隐藏的图标（^）。",
    ),
    text(
        "작업 표시줄 오른쪽의 아이콘 누르기",
        "Click an icon at the right end of the taskbar",
        "タスク バーの右側にあるアイコンをクリック",
        "单击任务栏右侧的图标",
    ),
    text("평소에는 다른 창 뒤에 있어요", "It normally sits behind other windows", "ふだんはほかのウィンドウの後ろにあります", "平时位于其他窗口后面"),
    text(
        "창에 가려져 있다가 필요할 때만 잠깐 앞으로 나와요. 늘 보이게 하려면 설정 → 다이나믹 아일랜드에서 \"바탕화면에 두기\"를 끄세요.",
        "Windows can cover it, and it comes to the front briefly when needed. To always see it, turn off “Keep on the desktop” in Settings → Dynamic Island.",
        "ウィンドウに隠れていて、必要なときだけ少しの間手前に出ます。常に表示するには、設定 → Dynamic Islandで「デスクトップに置く」をオフにしてください。",
        "平时会被窗口挡住，需要时才短暂显示到最前面。若要始终显示，请在 设置 → 灵动岛 中关闭“放在桌面上”。",
    ),
    text("늘 다른 창 위에 있어요", "It's always on top of other windows", "常にほかのウィンドウの手前にあります", "始终位于其他窗口上方"),
    text(
        "창 뒤로 보내려면 설정 → 다이나믹 아일랜드에서 \"바탕화면에 두기\"를 켜세요.",
        "To put it behind windows, turn on “Keep on the desktop” in Settings → Dynamic Island.",
        "ウィンドウの後ろに置くには、設定 → Dynamic Islandで「デスクトップに置く」をオンにしてください。",
        "若要放到窗口后面，请在 设置 → 灵动岛 中打开“放在桌面上”。",
    ),
    text("클립보드 기록이 켜져 있어요", "Clipboard history is on", "クリップボードの履歴がオンになっています", "剪贴板历史记录已打开"),
    text(
        "복사한 글·그림·파일을 이 PC에만 암호화해서 저장해요. 설정 → 클립보드에서 끌 수 있어요.",
        "Text, images, and files you copy are encrypted and saved only on this PC. Turn it off in Settings → Clipboard.",
        "コピーしたテキスト、画像、ファイルを暗号化して、このPCにだけ保存します。設定 → クリップボードでオフにできます。",
        "复制的文本、图片和文件会加密，并且只保存在这台电脑上。可在 设置 → 剪贴板 中关闭。",
    ),

    // 클립보드 기록 한 줄
    text("이미지", "Image", "画像", "图片").at("종류"),
    text("스크린샷", "Screenshot", "スクリーンショット", "屏幕截图").at("종류"),
    text("파일", "File", "ファイル", "文件").at("종류"),
    text("{name} 외 {count}개", "{name} and {count} more", "{name} ほか{count}個", "{name} 和另外 {count} 个文件"),
    text("이미지 그림", "image picture photo", "画像 イメージ 写真", "图片 图像 照片").at("검색어"),

    // 클립보드 탭
    text("목록으로 보기", "Show as a list", "一覧で表示", "以列表显示"),
    text("스크린샷 폴더", "Screenshots folder", "スクリーンショットのフォルダー", "屏幕截图文件夹"),
    text("고정하지 않은 기록 지우기", "Clear unpinned items", "ピン留めしていない履歴を消去", "清除未固定的记录"),
    text(
        "고정하지 않은 기록 {count}개를 지울까요?",
        "Clear {count} unpinned {count|item|items}?",
        "ピン留め以外の{count}件を消去しますか?",
        "清除 {count} 条未固定的记录？",
    ),
    text("되돌릴 수 없어요.", "This can't be undone.", "元に戻せません", "此操作无法撤消。"),
    text("지우기", "Clear", "消去", "清除"),
    text("취소", "Cancel", "キャンセル", "取消"),
    text("클립보드 기록 검색", "Search clipboard history", "クリップボードの履歴を検索", "搜索剪贴板历史记录"),
    text("검색", "Search", "検索", "搜索"),
    text("전체", "All", "すべて", "全部"),
    text("이미지", "Images", "画像", "图片").at("분류"),
    text("텍스트", "Text", "テキスト", "文本"),
    text("링크", "Links", "リンク", "链接").at("분류"),
    text("링크", "Link", "リンク", "链接").at("종류"),
    text("파일", "Files", "ファイル", "文件").at("분류"),
    text("고정", "Pinned", "ピン留め", "已固定").at("분류"),
    text("닫기", "Close", "閉じる", "关闭"),
    text("표시할 항목이 없어요", "Nothing to show", "表示する項目がありません", "没有可显示的项目"),
    text(
        "다른 분류를 선택하거나 검색어를 바꿔 보세요.",
        "Try another category or search term.",
        "別の分類を選ぶか、検索語を変えてみてください。",
        "请选择其他分类或更换搜索词。",
    ),
    text("기록이 없어요", "No history yet", "履歴はありません", "没有记录"),
    text(
        "글이나 그림, 파일을 복사하면 여기에 보여요.",
        "Text, images, and files you copy show up here.",
        "テキストや画像、ファイルをコピーすると、ここに表示されます。",
        "复制文本、图片或文件后会显示在这里。",
    ),
    text("스크린샷이 없어요", "No screenshots yet", "スクリーンショットはありません", "没有屏幕截图"),
    text(
        "스크린샷을 찍으면 여기에 보여요.",
        "Screenshots you take show up here.",
        "スクリーンショットを撮ると、ここに表示されます。",
        "截屏后会显示在这里。",
    ),

    // 다운로드 탭
    text("폴더 열기", "Open folder", "フォルダーを開く", "打开文件夹"),
    text("받는 중인 파일이 없어요", "No downloads in progress", "ダウンロード中のファイルはありません", "没有正在下载的文件"),
    text(
        "브라우저에서 파일을 받으면 여기에 보여요.",
        "Files you download in a browser show up here.",
        "ブラウザーでファイルをダウンロードすると、ここに表示されます。",
        "在浏览器中下载文件后会显示在这里。",
    ),
    text("이름을 정하는 중", "Waiting for the file name", "ファイル名を確認中", "正在确定文件名"),
    text("받는 중", "Downloading", "ダウンロード中", "正在下载"),
    text("받는 중 · {size}", "Downloading · {size}", "ダウンロード中 · {size}", "正在下载 · {size}"),
    text("받는 중 · {size} · {rate}", "Downloading · {size} · {rate}", "ダウンロード中 · {size} · {rate}", "正在下载 · {size} · {rate}"),
    text("최근 파일", "Recent files", "最近のファイル", "最近的文件"),
    text("파일 받는 중", "Downloading a file", "ファイルをダウンロード中", "正在下载文件"),
    text("파일 {count}개 받는 중", "Downloading {count} {count|file|files}", "{count}個のファイルをダウンロード中", "正在下载 {count} 个文件"),
    text("다운로드 중: {name}, {rate}", "Downloading: {name}, {rate}", "ダウンロード中: {name}、{rate}", "正在下载：{name}，{rate}"),
    text("다 받음", "Downloaded", "ダウンロード完了", "下载完成"),

    // 파일 트레이 탭
    text("모두 비우기", "Empty", "空にする", "清空"),
    text("{count}개", "{count} {count|item|items}", "{count}個", "{count} 个"),
    text("파일을 여기로 끌어 놓으세요", "Drop files here", "ここにファイルをドロップ", "将文件拖放到这里"),
    text(
        "잠깐 담아 두었다가 끌어서 다른 앱이나 폴더로 꺼낼 수 있어요.",
        "Hold them here for a while, then drag them out to another app or folder.",
        "しばらく置いておき、ほかのアプリやフォルダーへドラッグして取り出せます。",
        "可以暂时存放在这里，之后再拖到其他应用或文件夹。",
    ),
    text("{count}개 담음", "Added {count} {count|file|files}", "{count}個のファイルを入れました", "已放入 {count} 个文件"),

    // 알림 탭
    text("알림 설정", "Notification settings", "通知の設定", "通知设置"),
    text("{count}개", "{count}", "{count}件", "{count} 条").at("알림 수"),
    text("{count}개 · 실시간", "{count} · Live", "{count}件 · リアルタイム", "{count} 条 · 实时"),
    text("{count}개 · 배너 숨김", "{count} · Banners hidden", "{count}件 · バナー非表示", "{count} 条 · 横幅已隐藏"),
    text("실시간 · 배너 숨김 지원", "Live · Can hide banners", "リアルタイム · バナー非表示に対応", "实时 · 支持隐藏横幅"),
    text("배너 숨김 모드", "Banners hidden", "バナー非表示", "横幅已隐藏"),
    text("알림을 읽을 수 없어요", "Can't read notifications", "通知を読み取れません", "无法读取通知"),
    text(
        "설정 → 개인 정보 및 보안 → 알림에서 앱의 알림 접근을 허용해 주세요.",
        "Let apps access your notifications in Settings → Privacy & security → Notifications.",
        "設定 → プライバシーとセキュリティ → 通知で、アプリによる通知へのアクセスを許可してください。",
        "请在 设置 → 隐私和安全性 → 通知 中允许应用访问通知。",
    ),
    text("알림이 없어요", "No notifications", "通知はありません", "没有通知"),
    text(
        "Windows 방해 금지나 앱별 배너를 꺼도 알림이 오면 아일랜드에 보여요.",
        "New notifications show in the island even in Do not disturb, or with an app's banners turned off.",
        "応答不可のときやアプリのバナーがオフのときも、届いた通知をアイランドに表示します。",
        "即使开启了请勿打扰，或关闭了应用的横幅，收到的通知也会显示在灵动岛中。",
    ),
    text(
        "다른 앱의 Windows 알림이 오면 여기에도 보여요.",
        "Windows notifications from other apps also show up here.",
        "ほかのアプリからWindowsの通知が届くと、ここにも表示されます。",
        "收到其他应用的 Windows 通知时，也会显示在这里。",
    ),
    text("알림 지우기", "Clear this notification", "この通知を消去", "清除此通知"),

    // 음악 탭
    text("재생 중인 음악이 없어요", "Nothing is playing", "再生中の音楽はありません", "没有正在播放的音乐"),
    text(
        "Spotify·브라우저·미디어 플레이어 등에서 재생하면 여기에 나와요.",
        "Play something in Spotify, a browser, or Media Player to see it here.",
        "Spotify、ブラウザー、メディア プレーヤーなどで再生すると、ここに表示されます。",
        "在 Spotify、浏览器、媒体播放器等应用中播放后会显示在这里。",
    ),
    text("재생 중: {title}", "Now playing: {title}", "再生中: {title}", "正在播放：{title}"),
    text("재생 위치", "Playback position", "再生位置", "播放位置"),
    text("이전 곡", "Previous track", "前の曲", "上一首"),
    text("재생", "Play", "再生", "播放"),
    text("일시 정지", "Pause", "一時停止", "暂停"),
    text("다음 곡", "Next track", "次の曲", "下一首"),

    // 블루투스 탭
    text("블루투스 설정", "Bluetooth settings", "Bluetoothの設定", "蓝牙设置"),
    text("연결된 블루투스 기기가 없어요", "No Bluetooth devices connected", "接続中のBluetoothデバイスはありません", "没有已连接的蓝牙设备"),
    text(
        "이어폰·스피커·키보드 같은 기기를 연결하면 여기에 보여요.",
        "Connect earbuds, a speaker, a keyboard, or another device to see it here.",
        "イヤホン、スピーカー、キーボードなどを接続すると、ここに表示されます。",
        "连接耳机、音箱、键盘等设备后会显示在这里。",
    ),
    text("연결됨", "Connected", "接続済み", "已连接"),
    text("연결 끊김", "Disconnected", "切断されました", "已断开"),
    text("블루투스 기기", "Bluetooth device", "Bluetoothデバイス", "蓝牙设备"),

    // 사용 안내 탭
    text("Mactatus에 오신 걸 환영해요", "Welcome to Mactatus", "Mactatusへようこそ", "欢迎使用 Mactatus"),
    text(
        "지금 보이는 창이 다이나믹 아일랜드예요. 평소에는 작게 접혀 있고, 이렇게 열 수 있어요.",
        "This is the Dynamic Island. It's usually folded up small, and here's how to open it.",
        "いま表示されているのがDynamic Islandです。ふだんは小さく折りたたまれていて、次の方法で開けます。",
        "现在看到的就是灵动岛。它平时会缩成小小一条，可以用下面的方法打开。",
    ),
    text("시작하기", "Get started", "はじめる", "开始使用"),
    text(
        "설정 → 일반에서 이 안내를 다시 볼 수 있어요.",
        "You can see this guide again in Settings → General.",
        "この案内は、設定 → 全般でもう一度見られます。",
        "可在 设置 → 常规 中再次查看本指南。",
    ),

    // 잠깐 알림
    text("{count}개", "{count} new", "{count}件", "{count} 条").at("새 알림 수"),
    text("알림 열기", "Open the notification", "通知を開く", "打开通知"),
    text("스크린샷 저장됨", "Screenshot saved", "スクリーンショットを保存しました", "屏幕截图已保存"),
    text("배터리 사용", "On battery", "バッテリー使用中", "正在使用电池"),
    text("에너지 절약", "Energy saver", "省エネ機能", "节能模式"),
    text("음소거", "Muted", "ミュート", "已静音"),
];

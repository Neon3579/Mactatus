//! AI 사용량: 한도 이름, 리셋 시각, 한도 알림, 조회 오류.

use super::super::{Text, text};

pub static ROWS: &[Text] = &[
    // 한도 이름
    text("{hours}시간", "{hours}-hour", "{hours}時間", "{hours} 小时").at("한도 길이"),
    text("하루", "Daily", "1日", "每日"),
    text("{days}일", "{days}-day", "{days}日間", "{days} 天").at("한도 길이"),
    text("주간", "Weekly", "週間", "每周"),
    text("한도", "Limit", "上限", "限额"),
    text("모델", "Model", "モデル", "模型"),

    // 리셋까지 남은 시간
    text("{time} 후 리셋", "Resets in {time}", "{time}後にリセット", "{time}后重置"),
    text("곧 리셋", "Resets soon", "まもなくリセット", "即将重置"),
    text("{time} 후 리셋돼요.", "Resets in {time}.", "{time}後にリセットされます。", "将在 {time}后重置。"),
    text("곧 리셋돼요.", "Resets soon.", "まもなくリセットされます。", "即将重置。"),

    // 한도 알림
    text("{name} 한도 {percent}%", "{name} limit: {percent}% used", "{name}の上限を{percent}%使用", "{name}：限额已用 {percent}%"),
    text("남은 한도를 확인해 주세요.", "Check how much you have left.", "残りの使用量を確認してください。", "请留意剩余限额。"),
    text("{name} 한도가 리셋됐어요", "{name} limit has reset", "{name}の上限がリセットされました", "{name}：限额已重置"),
    text("다시 쓸 수 있어요.", "You can use it again.", "また使えるようになりました。", "现在可以继续使用。"),

    // 카드 아래의 설명
    text("주간 사용 비중: {parts}", "Weekly usage breakdown: {parts}", "週間使用量の内訳: {parts}", "每周用量占比：{parts}"),
    text("claude /usage 기준", "From claude /usage", "claude /usageの情報", "数据来自 claude /usage"),
    text("codex app-server 기준", "From codex app-server", "codex app-serverの情報", "数据来自 codex app-server"),
    text(
        "한도 즉시 리셋 쿠폰 {count}개 사용 가능",
        "{count} instant limit {count|reset|resets} available",
        "上限の即時リセットをあと{count}回使えます",
        "可立即重置限额 {count} 次",
    ),
    text(
        "무료 리셋 쿠폰 {count}개 보유",
        "{count} free limit {count|reset|resets} available",
        "無料リセットをあと{count}回使えます",
        "可免费重置限额 {count} 次",
    ),
    text(
        "오늘: 응답 {count}개 · 입력 {input} · 출력 {output} 토큰",
        "Today: {count} {count|response|responses} · {input} input · {output} output tokens",
        "今日: 応答{count}件 · 入力{input} · 出力{output}トークン",
        "今天：{count} 条回复 · 输入 {input} · 输出 {output} token",
    ),

    // 응답을 읽지 못함
    text(
        "Claude 응답을 읽지 못했어요.",
        "Couldn't read the response from Claude.",
        "Claudeからの応答を読み取れませんでした。",
        "无法读取 Claude 的响应。",
    ),
    text(
        "Claude 응답에 한도 정보가 없어요.",
        "The response from Claude has no limit information.",
        "Claudeからの応答に上限の情報がありません。",
        "Claude 的响应中没有限额信息。",
    ),
    text(
        "claude /usage 출력에서 한도를 찾지 못했어요.",
        "Couldn't find any limits in the output of claude /usage.",
        "claude /usageの出力に上限の情報が見つかりませんでした。",
        "在 claude /usage 的输出中找不到限额信息。",
    ),
    text(
        "Codex 응답을 읽지 못했어요.",
        "Couldn't read the response from Codex.",
        "Codexからの応答を読み取れませんでした。",
        "无法读取 Codex 的响应。",
    ),
    text(
        "Codex 응답에 한도 정보가 없어요.",
        "The response from Codex has no limit information.",
        "Codexからの応答に上限の情報がありません。",
        "Codex 的响应中没有限额信息。",
    ),
    text(
        "Gemini 응답을 읽지 못했어요.",
        "Couldn't read the response from Gemini.",
        "Geminiからの応答を読み取れませんでした。",
        "无法读取 Gemini 的响应。",
    ),
    text(
        "Gemini 응답에 한도 정보가 없어요.",
        "The response from Gemini has no limit information.",
        "Geminiからの応答に上限の情報がありません。",
        "Gemini 的响应中没有限额信息。",
    ),
    text(
        "Antigravity 응답을 읽지 못했어요.",
        "Couldn't read the response from Antigravity.",
        "Antigravityからの応答を読み取れませんでした。",
        "无法读取 Antigravity 的响应。",
    ),
    text(
        "Antigravity 응답에 한도 정보가 없어요.",
        "The response from Antigravity has no limit information.",
        "Antigravityからの応答に上限の情報がありません。",
        "Antigravity 的响应中没有限额信息。",
    ),

    // 연결 오류
    text(
        "{host} 응답이 늦어요(시간 초과).",
        "{host} took too long to respond (timed out).",
        "{host}からの応答がありません(タイムアウト)。",
        "{host} 响应过慢（超时）。",
    ),
    text("인터넷에 연결돼 있지 않아요.", "You're not connected to the internet.", "インターネットに接続されていません。", "未连接到互联网。"),
    text(
        "{host} 주소를 찾지 못했어요.",
        "Couldn't find the address of {host}.",
        "{host}のアドレスが見つかりませんでした。",
        "找不到 {host} 的地址。",
    ),
    text("연결이 중간에 끊겼어요.", "The connection was interrupted.", "接続が途中で切れました。", "连接中断。"),
    text(
        "{host}와 보안 연결을 맺지 못했어요.",
        "Couldn't make a secure connection to {host}.",
        "{host}と安全に接続できませんでした。",
        "无法与 {host} 建立安全连接。",
    ),
    text("{host}에 연결하지 못했어요.", "Couldn't connect to {host}.", "{host}に接続できませんでした。", "无法连接到 {host}。"),

    // Antigravity 한도 서버
    text(
        "Antigravity는 켜져 있지만 접속 정보를 찾지 못했어요. Antigravity 업데이트로 방식이 바뀐 것 같아요.",
        "Antigravity is running, but its connection details couldn't be found. An Antigravity update may have changed how this works.",
        "Antigravityは起動していますが、接続情報が見つかりませんでした。Antigravityの更新で仕組みが変わった可能性があります。",
        "Antigravity 正在运行，但找不到连接信息。可能是 Antigravity 更新后改变了方式。",
    ),
    text(
        "Antigravity 한도 서버의 포트를 찾지 못했어요.",
        "Couldn't find the port of Antigravity's limit server.",
        "Antigravityの上限サーバーのポートが見つかりませんでした。",
        "找不到 Antigravity 限额服务器的端口。",
    ),
    text(
        "Antigravity가 한도 요청을 거부했어요(접속 정보가 맞지 않아요).",
        "Antigravity refused the limit request (the connection details don't match).",
        "Antigravityが上限の問い合わせを拒否しました(接続情報が一致しません)。",
        "Antigravity 拒绝了限额请求（连接信息不匹配）。",
    ),
    text(
        "Antigravity가 한도 요청을 알아듣지 못했어요(HTTP 404). 업데이트로 요청 방식이 바뀐 것 같아요.",
        "Antigravity didn't recognize the limit request (HTTP 404). An update may have changed how requests work.",
        "Antigravityが上限の問い合わせを認識しませんでした(HTTP 404)。更新で問い合わせ方法が変わった可能性があります。",
        "Antigravity 无法识别限额请求（HTTP 404）。可能是更新后改变了请求方式。",
    ),
    text(
        "Antigravity에서 한도 정보를 받지 못했어요(HTTP {status}).",
        "Couldn't get limit information from Antigravity (HTTP {status}).",
        "Antigravityから上限の情報を取得できませんでした(HTTP {status})。",
        "无法从 Antigravity 获取限额信息（HTTP {status}）。",
    ),
    text(
        "Antigravity 한도 서버에 연결하지 못했어요.",
        "Couldn't connect to Antigravity's limit server.",
        "Antigravityの上限サーバーに接続できませんでした。",
        "无法连接到 Antigravity 限额服务器。",
    ),

    // 서비스마다의 조회 오류
    text(
        "Claude Code에 로그인돼 있지 않아요.",
        "You're not signed in to Claude Code.",
        "Claude Codeにログインしていません。",
        "尚未登录 Claude Code。",
    ),
    text(
        "Claude Code 로그인이 만료됐어요. 터미널에서 claude를 한 번 실행해 주세요.",
        "Your Claude Code sign-in has expired. Run claude once in a terminal.",
        "Claude Codeのログインの有効期限が切れました。ターミナルでclaudeを一度実行してください。",
        "Claude Code 登录已过期。请在终端中运行一次 claude。",
    ),
    text(
        "Claude Code 토큰이 만료됐어요. 터미널에서 claude를 한 번 실행하거나, 설정에서 자동 갱신을 켜 주세요.",
        "Your Claude Code token has expired. Run claude once in a terminal, or turn on “Use claude when the token expires” in Settings.",
        "Claude Codeのトークンの期限が切れました。ターミナルでclaudeを一度実行するか、設定で「トークンの期限が切れたらclaudeで読み直す」をオンにしてください。",
        "Claude Code 令牌已过期。请在终端中运行一次 claude，或在设置中打开“令牌过期时通过 claude 重新读取”。",
    ),
    text(
        "Claude 사용량 API 오류(HTTP {status})",
        "Claude usage API error (HTTP {status})",
        "Claude使用量APIのエラー(HTTP {status})",
        "Claude 用量 API 错误（HTTP {status}）",
    ),
    text("claude 명령을 찾지 못했어요.", "Couldn't find the claude command.", "claudeコマンドが見つかりませんでした。", "找不到 claude 命令。"),
    text(
        "claude를 실행할 작업 폴더를 만들지 못했어요.",
        "Couldn't create a working folder for running claude.",
        "claudeを実行するための作業フォルダーを作成できませんでした。",
        "无法创建用于运行 claude 的工作文件夹。",
    ),
    text(
        "claude /usage 응답이 너무 늦어요.",
        "claude /usage took too long to respond.",
        "claude /usageの応答に時間がかかりすぎました。",
        "claude /usage 响应过慢。",
    ),
    text("claude /usage 실행에 실패했어요.", "Couldn't run claude /usage.", "claude /usageを実行できませんでした。", "无法运行 claude /usage。"),
    text("Codex에 로그인돼 있지 않아요.", "You're not signed in to Codex.", "Codexにログインしていません。", "尚未登录 Codex。"),
    text("codex를 찾지 못했어요.", "Couldn't find codex.", "codexが見つかりませんでした。", "找不到 codex。"),
    text("codex를 실행하지 못했어요.", "Couldn't run codex.", "codexを実行できませんでした。", "无法运行 codex。"),
    text("codex가 사용량을 돌려주지 않았어요.", "codex didn't return any usage.", "codexから使用量が返されませんでした。", "codex 没有返回用量。"),
    text("codex 응답 오류: {error}", "codex returned an error: {error}", "codexがエラーを返しました: {error}", "codex 返回错误：{error}"),
    text("Gemini CLI에 로그인돼 있지 않아요.", "You're not signed in to Gemini CLI.", "Gemini CLIにログインしていません。", "尚未登录 Gemini CLI。"),
    text(
        "Gemini CLI가 API 키 방식이에요.",
        "Gemini CLI is using an API key.",
        "Gemini CLIはAPIキーを使用しています。",
        "Gemini CLI 使用的是 API 密钥。",
    ),
    text(
        "Gemini CLI 개인 무료 등급은 지원이 종료됐어요.",
        "The free individual tier of Gemini CLI is no longer supported.",
        "Gemini CLIの個人向け無料枠はサポートが終了しました。",
        "Gemini CLI 的个人免费层级已停止支持。",
    ),
    text(
        "Gemini CLI 할당량을 볼 수 있는 구독이 없어요.",
        "Your account has no subscription that shows Gemini CLI quotas.",
        "Gemini CLIの割り当てを確認できるサブスクリプションがありません。",
        "没有可查看 Gemini CLI 配额的订阅。",
    ),
    text(
        "Gemini 할당량 API 오류(HTTP {status})",
        "Gemini quota API error (HTTP {status})",
        "Gemini割り当てAPIのエラー(HTTP {status})",
        "Gemini 配额 API 错误（HTTP {status}）",
    ),
    text(
        "Gemini CLI 토큰이 만료됐어요. 터미널에서 gemini를 한 번 실행해 주세요.",
        "Your Gemini CLI token has expired. Run gemini once in a terminal.",
        "Gemini CLIのトークンの期限が切れました。ターミナルでgeminiを一度実行してください。",
        "Gemini CLI 令牌已过期。请在终端中运行一次 gemini。",
    ),
    text(
        "Gemini CLI 토큰을 갱신하지 못했어요. 터미널에서 gemini를 한 번 실행해 주세요.",
        "Couldn't renew the Gemini CLI token. Run gemini once in a terminal.",
        "Gemini CLIのトークンを更新できませんでした。ターミナルでgeminiを一度実行してください。",
        "无法更新 Gemini CLI 令牌。请在终端中运行一次 gemini。",
    ),
    text(
        "Antigravity 앱을 켜면 사용량을 볼 수 있어요.",
        "Open the Antigravity app to see its usage.",
        "Antigravityアプリを起動すると、使用量を確認できます。",
        "打开 Antigravity 应用后即可查看用量。",
    ),
    text("조회 중 오류가 났어요.", "Something went wrong while checking usage.", "使用量の確認中にエラーが発生しました。", "查询用量时出错。"),
    text("요청 주소가 잘못됐어요.", "The request address is invalid.", "リクエスト先のアドレスが正しくありません。", "请求地址无效。"),
    text("루프백 주소가 아니에요.", "That isn't a loopback address.", "ループバックアドレスではありません。", "不是环回地址。"),

    // AI 사용량 탭
    text("방금 업데이트", "Updated just now", "たった今更新", "刚刚更新"),
    text("{minutes}분 전 업데이트", "Updated {minutes} min ago", "{minutes}分前に更新", "{minutes} 分钟前更新"),
    text("새로 고치는 중…", "Refreshing…", "更新中…", "正在刷新…"),
    text("불러오는 중…", "Loading…", "読み込み中…", "正在加载…"),
    text(
        "표시할 서비스가 없어요. 설정에서 서비스를 켜거나 각 CLI에 로그인해 주세요.",
        "No services to show. Turn one on in Settings, or sign in to its CLI.",
        "表示するサービスがありません。設定でサービスをオンにするか、各CLIにログインしてください。",
        "没有可显示的服务。请在设置中打开服务，或登录相应的 CLI。",
    ),

    // 알림 영역 아이콘
    text("{name} 확인 필요", "{name} needs attention", "{name}: 確認が必要です", "{name} 需要处理"),
    text("한도 알림 {count}개", "{count} limit {count|alert|alerts}", "上限の通知{count}件", "{count} 条限额提醒"),
];

# 0단계 검증 결과

> 확인 날짜 2026-10-15 · macOS 27.0.1 (26A434) · MacBook Air M2 · Xcode 26.6 / Swift 6.3
> 검증 코드: `spikes/usage/`(사용량), `spikes/probe/`(권한 없이 확인), `spikes/SpikeLab/`(권한이 필요한 검증용 앱)

## 한눈에 보기

| # | 항목 | 판정 | 요약 |
|---|---|---|---|
| 1 | Claude 사용량 API | **가능(우회 필요)** | API는 정상. 단 키체인 토큰이 자주 만료돼 있음 → `claude`를 가상 터미널로 띄워 `/usage`를 읽으면 토큰도 갱신됨 |
| 2 | Codex 사용량 | **가능** | 실시간 API(`wham/usage`)와 `codex app-server` 모두 정상. 요금제마다 한도 창 구성이 다름 |
| 3 | Gemini CLI 할당량 | **불가능** | 개인용 Gemini Code Assist 지원 종료. 대신 **Antigravity** 할당량은 읽을 수 있음 |
| 4 | mediaremote-adapter | **가능** | macOS 27에서 재생 정보 읽기·재생 제어 정상. 직접 호출은 막혀 있음 |
| 5 | 노치 패널(전체 화면 포함) | **가능(우회 필요)** | 전체 화면 전환 때 시스템이 패널을 아래로 옮김 → 위치를 다시 잡으면 정상 |
| 6 | 블루투스 기기 배터리 | **가능** | 연결 알림 등록·배터리(왼쪽·오른쪽·케이스) 읽기 정상. 연결이 끊기는 순간 알림은 미확인 |
| 7 | 메뉴바 아이콘 목록·캡처 | **가능(방식 변경)** | 창 목록 방식은 macOS 27에서 불가 → 손쉬운 사용 API로 목록·누르기 가능 |
| 8 | ⌘ 끌기로 아이콘 이동 | **미검증** | 사용자 요청으로 실제 아이콘 이동 테스트는 제외. 테스트용 아이콘은 자리가 없어 의미 있는 결과 없음 |
| 9 | 메뉴바 밖에 놓기 | **미검증** | 8번과 같은 이유 |
| 10 | 편집 모드용 덮개 창 | **가능** | 메뉴바 위에 보이고 클릭·끌기를 가로챔 |

---

## 1. Claude 사용량 — 가능(우회 필요)

**실시간 API**
- `GET https://api.anthropic.com/api/oauth/usage`
  - 헤더: `Authorization: Bearer <키체인 토큰>`, `anthropic-beta: oauth-2025-04-20`
  - 토큰: 키체인 `Claude Code-credentials` → `claudeAiOauth.accessToken`(`/usr/bin/security`로 읽으면 확인 창 없음)
- 응답(HTTP 200)에서 쓸 값
  - `five_hour.utilization`·`resets_at`(5시간 세션), `seven_day.utilization`·`resets_at`(주간)
  - `limits[]`: `kind`, `group`, `percent`, `severity`, `resets_at` — 화면에 그대로 쓰기 좋은 정리본
  - `seven_day_breakdown.rows[]`: 주간 사용 비중(이번 확인: Claude Code 79%, Cowork 21%)
  - `extra_usage`, `spend`: 추가 크레딧 정보
- 필드 이름이 자주 바뀌는 흔적이 있음(`iguana_necktie`, `cedar_ember` 같은 코드명 필드 다수) → 모르는 필드는 무시하고, `limits[]` → `five_hour`/`seven_day` 순서로 읽는다

**토큰 만료 문제**
- 이 맥에서는 Claude를 데스크톱 앱으로만 써서 CLI 토큰이 **5.6일째 만료** 상태였음 → API는 401
- `claude auth status`로는 갱신되지 않음
- **해결:** `claude`를 가상 터미널(PTY)에서 띄워 `/usage`를 보내면 모델 요청 없이(사용량 소모 없음) 토큰이 갱신되고(만료 −8104분 → +479분), 화면에서 세션 %도 읽을 수 있음
  - 실행 옵션: `--allowed-tools "" --strict-mcp-config --settings '{"disableAllHooks":true}'`
- **우리 앱은 토큰을 직접 갱신하지 않는다.** Claude Code가 refresh token을 교체하므로 우리가 갱신하면 Claude Code 로그인이 풀릴 수 있음

**로컬 로그(오늘 토큰)**
- `~/.claude/projects/**/*.jsonl` + 데스크톱 앱 세션 `~/Library/Application Support/Claude/local-agent-mode-sessions/**/.claude/projects/**/*.jsonl`
- `type == "assistant"` 줄의 `message.usage`를 `message.id`+`requestId`로 중복 제거해 합산 → 정상 동작

## 2. Codex 사용량 — 가능

- **실시간 API:** `GET https://chatgpt.com/backend-api/wham/usage`
  - 헤더: `Authorization: Bearer <access_token>`, `ChatGPT-Account-Id: <account_id>` (`~/.codex/auth.json`의 `tokens`)
  - 응답: `plan_type`, `rate_limit.primary_window`/`secondary_window`(`used_percent`, `limit_window_seconds`, `reset_at`), `credits`, `rate_limit_reset_credits`
- **CLI 경로:** `codex -s read-only -a never app-server` → JSON-RPC 한 줄씩
  - `initialize` → `account/rateLimits/read`: `rateLimits.primary`(`usedPercent`, `windowDurationMins`, `resetsAt`), `planType`, 무료 리셋 쿠폰 목록
  - `account/read`는 `params`가 필요함(`{}`)
- **요금제마다 창 구성이 다름**
  - 지금(free): 30일 창 1개(`secondary`는 null)
  - 10/2 세션 로그(plus 시절): 5시간 창 + 주간 창
  - → 화면은 창 개수·길이를 고정하지 말고 받은 대로 그린다
- **주의**
  - npm으로 설치된 전역 `codex`는 설치가 깨져 실행 안 됨(`@openai/codex-darwin-arm64` 누락). ChatGPT 앱 안의 `/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex`는 정상
  - 세션 로그(`~/.codex/sessions`)는 마지막 기록이 10/2라 오래됨 → 보조 정보로만 사용
  - 토큰은 직접 갱신하지 않는다(만료까지 약 205시간 남음, 만료되면 Codex에 맡김)

## 3. Gemini — Gemini CLI는 불가능, Antigravity는 가능

**Gemini CLI(`cloudcode-pa.googleapis.com`)**
- 토큰은 메모리에서만 갱신해 호출 성공(Google refresh token은 교체되지 않음)
- `loadCodeAssist`: 무료 등급이 `UNSUPPORTED_CLIENT` — "개인용 Gemini Code Assist 지원이 종료됐으니 Antigravity로 옮기라"는 안내
- `retrieveUserQuota`: 403 `SUBSCRIPTION_REQUIRED`
- → 이 계정으로는 Gemini CLI 할당량을 보여줄 수 없음

**Antigravity(대안)**
- Antigravity 앱이 켜져 있으면 로컬 `language_server`에 물어볼 수 있음
  - 프로세스 인자에서 `--csrf_token` 확인, `lsof`로 대기 포트 확인
  - `POST http(s)://127.0.0.1:<포트>/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary` (헤더 `X-Codeium-Csrf-Token`, `Connect-Protocol-Version: 1`)
- 응답: 모델 그룹별 5시간·주간 잔여 비율과 리셋 시각
  - "Gemini Models"(Gemini Flash·Pro): `gemini-5h`, `gemini-weekly`
  - "Claude and GPT models": `3p-5h`, `3p-weekly`
- `GetUserStatus`에는 모델별 잔여 비율과 요금제(Pro)도 있음
- 앱이 꺼져 있을 때 쓸 클라우드 경로는 미검증

**Antigravity 2.34 이후 바뀐 점 — 우회 필요(2026-12-17, 외부 보고 근거 · 이 맥에서는 아직 확인 전)**
- 증상: Antigravity가 켜져 있어도 카드에 "Antigravity 앱을 켜면 Gemini 한도를 볼 수 있어요"만 뜸
- 원인: 앱(허브 모드)이 띄우는 language_server 실행 인자에 `--csrf_token`이 없다. 토큰은 환경 변수 `ANTIGRAVITY_SERVER_CSRF_TOKEN`으로 넘긴다(macOS 2.34.0·2.38.0 보고: CodexBar 이슈 #5164·PR #5288). 포트도 `--https_server_port 0`이라 실행 때 정해진다
  - 실행 인자에서만 토큰을 찾던 코드는 서버를 못 찾은 것으로 판단했다
- 수정: 같은 사용자 프로세스의 실행 인자·환경 변수를 `sysctl(KERN_PROCARGS2)`로 읽는다(토큰 하나만 골라 메모리에서만 사용). 실행 인자 `--csrf_token`도 계속 지원. 포트는 그대로 lsof(`[::1]`에서 기다리는 경우 포함), HTTPS를 먼저 묻는다
- Windows 2.38은 `~/.gemini/antigravity/daemon/hub_<포트>.json`(`pid`·`httpsPort`·`httpPort`·`csrfToken`)에도 적는다는 보고(Win-CodexBar #1134)가 있어, 환경 변수에서 못 찾으면 예비로 본다(읽기만)
- 토큰 없이 물으면 401 `missing CSRF token`
- 실패하면 카드에 어디서 막혔는지 표시: 앱 꺼짐 / 접속 정보 못 찾음 / 포트 못 찾음 / 거부(401·403) / 경로 없음(404)
- 다 쓴 한도 창은 `remainingFraction`이 빠진 채 올 수 있다(proto3 JSON은 0을 생략, 추정) → 리셋 시각이 있으면 0으로 본다
- 공식 대안: Antigravity CLI(`agy`) 1.5.22부터 `agy usage --json`이 같은 그룹·창(5시간·주간)을 JSON으로 준다. agy에 따로 로그인해야 하며, CodexBar는 이 경로만 남겼다

## 4. 음악 제어 — 가능

- MediaRemote를 직접 부르면 빈 결과(재생 중인데도 `IsPlaying=false`) → macOS 15.4 이후 제한이 27에서도 유지됨
- **mediaremote-adapter**(BSD-3)
  - cmake 없이 clang으로 직접 빌드 가능(`src/adapter/*.m`, `src/private/MediaRemote.m`, `src/utility/*.m` → 프레임워크)
  - `test` 통과, `get`으로 Apple Music 재생 정보(제목·아티스트·앨범·길이·경과 시간·앱 번들 ID) 확인
  - `send 2`(재생/일시정지 전환) 정상
  - 앨범 아트는 이번엔 비어 있었음 → 1단계 이후 `stream`으로 재확인

**4단계에서 확인한 것(2026-10-16, macOS 27.0.1)**
- `Vendor/mediaremote-adapter`(v0.7.7)를 clang으로 빌드해 `Contents/Frameworks`에 넣고 앱 인증서로 서명 → `/usr/bin/perl … stream --micros`로 Apple Music 재생 정보(앨범아트 포함) 수신
- `src/adapter/test.m`은 테스트 클라이언트 헤더가 필요해 빌드에서 뺌(`test` 명령만 못 씀)
- perl은 부모(앱)가 죽어도 다음 재생 정보가 바뀔 때까지 남는다 → 앱 종료(SIGTERM 포함) 때 직접 끄고, 시작할 때 남은 것을 정리
- 이퀄라이저를 SwiftUI `TimelineView`로 초당 20번 그리면 앱 CPU 약 9% → Core Animation 반복 애니메이션으로 바꾸니 안정 상태 약 0.85%(서랍·시스템 측정 포함)

## 5. 노치 패널 — 가능(우회 필요)

- 노치 위치: x 645.5, 폭 179, 높이 32pt / 메뉴바 높이 33pt(`auxiliaryTopLeftArea`·`auxiliaryTopRightArea`로 계산)
- 창 설정: `NSPanel`(테두리 없음, 비활성) + 레벨 `mainMenu + 3` + `canJoinAllSpaces`·`stationary`·`fullScreenAuxiliary`·`ignoresCycle`
- 데스크톱: 정상 표시
- **전체 화면:** 전환 순간 시스템이 패널을 화면 아래쪽(y 92)으로 옮김. `constrainFrameRect`를 무시하는 것만으로는 부족 → **Space가 바뀔 때마다 프레임을 다시 위로 설정**하면 전체 화면 위에서도 정상 표시
- 전체 화면에서 마우스 올림 → 펼침/접힘 정상

## 6. 블루투스 — 가능

- 블루투스 권한 필요. **허용 창이 떠 있는 동안 `pairedDevices()` 호출이 멈춤** → 앱에서는 메인 스레드 밖에서 처음 호출할 것
- `IOBluetoothDevice.register(forConnectNotifications:)`: 등록 즉시 이미 연결된 기기(AirPods Pro)를 알려 줌
- 비공개 배터리 속성: `batteryPercentLeft`·`Right`·`Case`가 읽힘(100/100/100 → 테스트 중 왼쪽 0으로 바뀜)
- 1분 동안 연결이 끊기거나 새로 연결되는 일은 기록되지 않아 그 순간의 알림은 미확인 → 5단계에서 확인
- `system_profiler SPBluetoothDataType -json`은 연결이 끊긴 기기의 마지막 배터리 값도 보여줌(보조 수단)
- **5단계(2026-10-16):** 연결·끊김 알림은 메인이 아니라 IOBluetooth 내부 큐(`com.apple.bluetooth.iobluetooth.coordinatorQueue`)에서 온다. 받는 쪽을 메인 액터로 표시하면 Swift 격리 검사로 앱이 멈춘다 → 받자마자 메인으로 넘긴다. AirPods 연결 알림 정상 확인

## 6-1. 다운로드 진행률 — 가능(5단계, 2026-10-16)

- 다운로드 폴더에 `Progress.addSubscriber(forFileURL:)`로 구독하면 Safari·Chrome이 Finder용으로 공개하는 `NSProgress`를 받는다
- **받은 Progress의 `fileURL` 속성은 비어 있다.** 파일 경로는 `userInfo[.fileURLKey]`에만 있다(`fileURL`만 읽어 모든 다운로드를 버리던 버그의 원인)
- 끝날 때(unpublish) 취소가 아니고 진행률이 끝까지 갔으면 다 받은 것으로 본다(다운로드 폴더 권한 없이도 판단 가능)
- 시험: 브라우저 없이 `Progress(kind: .file, fileURL:)`를 `publish()`하는 작은 프로그램으로 확인

## 6-2. Caps Lock 알림 — 가능(5단계, 2026-10-16)

- Caps Lock 키로 한/영을 바꾸도록 설정하면, 짧게 눌러 입력 소스만 바꿀 때도 `flagsChanged` 이벤트에 Caps Lock이 켜진 것처럼 온다
- 0.2초 뒤 실제 상태(`NSEvent.modifierFlags`)를 읽고, 입력 소스 변경 알림(`com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged`, 분산 알림)이 오면 한/영 전환으로 보고 띄우지 않거나 지운다(사용자 확인)

## 7. 메뉴바 아이콘 목록·캡처 — 가능(방식 변경)

**macOS 27에서 바뀐 점**
- 상태 아이템이 더 이상 앱별 창이 아님. `MenuBarAgent`(/System/Library/CoreServices)가 장면(scene) 단위로 그림
  - `CGWindowList`의 layer 25에 다른 앱 아이콘이 나오지 않음, 우리 앱 아이템 창도 목록에 없음
  - → Ice 같은 기존 "창 목록" 방식은 쓸 수 없음
- 자리가 모자라면 아이콘을 숨겨 두는 **기본 « 버튼("가려진 메뉴 막대 항목 보기")**이 있음
  - 이번 확인 때 LM Studio·Antigravity·Notion이 숨겨져 있었고, 테스트용 아이콘 ①②③도 바로 여기로 들어감
  - « 버튼 자체는 AXPress를 지원하지 않음(AXError −25206)

**손쉬운 사용 API로 가능한 것**
- 앱마다 `AXExtrasMenuBar`의 자식 → 모든 메뉴바 아이콘의 앱·위치·크기·`AXPress`(16개 확인)
  - 시스템 아이콘(Wi-Fi·Bluetooth·배터리·제어 센터·시계)은 `MenuBarAgent` 소유
  - 숨겨진 아이콘은 « 근처에 겹친 위치로 나옴 → 숨김 여부 구분 가능
- **숨겨진 아이콘도 옮기지 않고 `AXPress`로 바로 실행됨**(숨겨진 Notion 아이콘 → Notion 검색 창 열림)
- 화면 기록 권한으로 메뉴바 영역을 캡처해 잘라내면 보이는 아이콘의 이미지를 얻을 수 있음. 숨겨진 아이콘은 화면에 그려지지 않으므로 보일 때 캐시해 두거나 앱 아이콘으로 대신해야 함

**주의**
- 우리 앱 자신의 상태 아이템에 다른 스레드에서 AX를 호출하면 크래시(앱 내부에서 처리됨) → 우리 아이템은 AX를 쓰지 말고 직접 다룬다

## 8·9. ⌘ 끌기 이동, 메뉴바 밖에 놓기 — 3단계 재검증에서 가능 (2026-10-15)

0단계에서는 테스트 아이콘이 « 안으로 들어가 결과가 없었고, 3단계 시작 때 테스트 아이콘(┃①②)만으로 다시 확인했다(`spikes/SpikeLab` `reverify`, `reverify2`).

- **저장 위치값으로 놓기 → 가능.** 만들기 전에 `NSStatusItem Preferred Position <이름>`을 우리 앱 설정에 쓰면 그 순서대로 놓인다(값이 클수록 왼쪽, 실제 x와 비례하지는 않음). 이미 꽉 찬 메뉴바에서는 맨 왼쪽 것부터 « 로 들어간다
- **⌘-끌기 합성 → 가능.** ①을 ② 오른쪽으로 끌어 순서가 바뀜
- **메뉴바 밖에 놓기:** `removalAllowed` 아이콘은 사라짐(`isVisible=false`). 기본 아이콘은 확인 못 함(자리가 없어 보이지 않았음)
- **구분자로 숨기기(macOS 27 규칙)**
  - 자리가 모자라면 **왼쪽 끝 아이콘부터** « 안으로 들어간다
  - 구분자를 조금(60) 넓히면 왼쪽 끝 아이콘 일부가, 적당히(150) 넓히면 구분자 왼쪽 아이콘 전부가 « 로 들어간다
  - 너무 넓히면(300, 2000) **구분자 자신이 « 로 숨는다** → 화면 밖으로 밀어내는 Hidden Bar·Ice 방식은 안 됨
  - 결론: 아이콘을 숨길 곳은 « 밖에 없다. 서랍에 넣은 아이콘도 « 안에 함께 보인다
- **숨겨진 다른 앱 아이콘 누르기:** 숨겨진 AlDente에 `AXPress` → 팝오버가 « 근처 메뉴바 바로 아래에 정상으로 열림

**3단계 서랍을 만들며 추가로 확인한 것(2026-10-15, macOS 27.0.1)**
- 자리가 모자라면 왼쪽부터 한 지점에서 잘린다: 그 지점 왼쪽은 모두 « 안, 오른쪽은 모두 보임(빈자리가 있어도 왼쪽 작은 아이콘을 끼워 넣지 않음)
- 숨은 아이콘은 ⌘-끌기로 옮길 수 없다 → 자기 아이콘이 서랍 쪽(⌄ 왼쪽)에 숨으면 끌어서는 못 꺼낸다
- 이미 놓인 아이템의 `autosaveName`을 바꾸거나 `isVisible`을 껐다 켜도 자리는 그대로다
- **새 이름**으로 만들 때만 `Preferred Position` 값이 쓰인다. 값은 실제 x와 비례하지 않는다: 437은 ⌄ 왼쪽 맨 끝(숨김), 150은 시스템 아이콘들 사이(⌄ 오른쪽)
- macOS는 이름별 자리를 따로(MenuBarAgent 보호 폴더) 기억해서, ⌘-끌기로 옮긴 자리가 다음 실행에도 유지된다. 다시 켜진 다른 앱 아이콘은 그 앱이 기억하는 예전 자리로 돌아온다
- SwiftUI `MenuBarExtra`는 이름을 정할 수 없어(Item-0, Item-1) → AI·시스템 아이콘은 `NSStatusItem`을 직접 만든다(`App/UI/StatusItemHost.swift`). `openSettings`도 장면 밖에서는 안 되어 설정 창을 직접 띄운다
- 우리 앱의 `NSStatusItem`은 `NSApp.windows`의 NSStatusBarWindow `statusItem` 값으로 찾을 수 있다(KVC). 이번에는 쓰지 않음
- **"메뉴 막대에서 허용"(시스템 설정 → 메뉴 막대, 2026-10-16):** 앱을 끄면 아이콘이 메뉴바와 « 에서 모두 사라진다. 앱의 `AXExtrasMenuBar`에는 그대로 남아(« 자리 좌표) `AXPress`로 메뉴가 열린다(AlDente로 확인). 끈 아이콘과 « 에 숨은 아이콘은 속성(AXEnabled·AXSubrole 등)이 같아 구별할 수 없고, 끈 상태는 MenuBarAgent 보호 폴더에 있어 읽을 수 없다 → 서랍을 이 설정에 맡기는 방식으로 재설계
- 상태 아이템 클릭 이벤트의 좌표는 실제 누른 곳이 아니라 버튼 가운데로 온다(⌄ 빈 공간 클릭 판단이 틀렸던 원인)

## 10. 편집 모드용 덮개 창 — 가능

- 메뉴바 위에 반투명 창을 레벨 `statusBar + 1`(26)부터 `screenSaver`(1000)까지 띄워 캡처 → 모든 레벨에서 메뉴바 위에 보임(픽셀 색 비교로 확인)
- 덮개 창이 클릭·⌘ 끌기를 모두 받아서(mouseDown·mouseUp, drag 15개), 아래 아이콘은 움직이지 않음


## 11. 손쉬운 사용 권한과 서명 (3단계에서 확인, 2026-10-15)

- 임시 서명(ad-hoc) 앱은 macOS가 서명값(cdhash)만으로 알아본다. 빌드마다 값이 바뀌어 시스템 설정의 항목과 실제 앱이 어긋나고, 켜져 있어도 거부된다
- 자체 서명 인증서로 서명하면 "번들 ID + 인증서" 기준이 되지만, 그 인증서의 **코드 서명 신뢰를 "항상 신뢰"로 바꾸기 전에는** 계속 거부됐다(AX 호출 오류 -25211). 바꾼 즉시 허용됨
- 터미널에서 실행 파일을 직접 띄우면 macOS가 권한을 그 터미널 쪽 프로세스(이 환경에서는 `claude`) 기준으로 판단한다. `open`으로 띄우면 앱 자신 기준
- macOS 27에서는 손쉬운 사용 권한 목록 이름이 "기기 제어 및 데이터 접근"으로 바뀌었다

---

## 12. 화면 언어와 번역 도구 — 가능 (2026-12-23, GitHub의 macOS 26.7.3 · Xcode 26.6 · Swift 6.3.3과 macOS 27.0.1 · Xcode 27.1 · Swift 6.4)

- 라이브러리 타깃의 `String(localized:)`와 SwiftUI 글자도 앱 묶음(`Bundle.main`)에서 번역을 찾는다 → 번역 파일은 앱에 하나만 둔다. `swift test`에는 앱 묶음이 없어 열쇠인 한국어가 그대로 나온다
- 번역 파일(`.xcstrings`)은 `xcrun xcstringstool compile`이 언어별 폴더(`ko.lproj` 등)로 바꾼다. 한 번에 파일 하나만 받는다
- `CFBundleDevelopmentRegion`이 `en`이면 네 언어가 아닐 때(번체 중국어 포함) 영어로 나온다. 한국어로 볼 때도 번역 파일에 없는 문구는 영어로 나오므로 한국어 값도 모두 적는다
- 컴파일러에 `-emit-localized-strings -emit-localized-strings-path <폴더>`를 주면 번역 대상 문구를 소스 파일마다 하나씩 뽑아 준다 → 번역 파일과 견주어 빠진 것을 찾는다. `String(localized: 조건 ? "가" : "나")`와 보통 `String` 글자는 뽑지 않고 번역도 되지 않는다
- 이 옵션은 Xcode의 컴파일러에만 있다. swift.org에서 받은 Swift(6.4.4)에는 없어서 그대로 주면 빌드가 실패한다 → `scripts/build.sh`가 먼저 확인하고, 없으면 옵션과 번역 검사 없이 빌드한다
- macOS는 앱이 켜질 때 한 번 언어를 정한다. 앱 자신의 `AppleLanguages`를 바꾸면(시스템 설정의 앱별 언어와 같은 값) 다시 켜야 바뀐다
- 켜진 앱으로 확인했다. 맥의 언어 목록을 바꿔 켜면(macOS 26에서 아홉 가지, 27에서 열한 가지) 목록에서 먼저 나오는 네 언어로 뜨고, 없으면(프랑스어, 번체 중국어) 영어로 뜬다. 설정에서 언어를 고르고 "지금 다시 시작"을 누르면 1~2초 안에 그 언어로 다시 켜지고, "시스템 설정 따름"으로 되돌리면 저장한 값이 지워진다
- macOS 27에서는 방금 꺼진 앱을 `open`으로 열면 실패할 때가 있다(오류 -600. 앱이 꺼진 것을 시스템이 아직 모르는 짧은 사이). 한 번만 열면 앱이 꺼진 채로 남을 수 있어서, "지금 다시 시작"은 앱이 켜진 것을 볼 때까지 1초마다 다시 연다. 이렇게 고친 뒤 macOS 26에서 24번, 27에서 48번 잇달아 눌러 모두 켜졌고, 27에서는 첫 번째가 실패해 두 번째에 켜진 적도 있다
- macOS 27에서 끈 앱이 저절로 다시 켜지던 문제는 고쳤다. 까닭은 메뉴 막대를 그리는 MenuBarAgent에 있었다. 앱이 메뉴바 아이콘을 여럿 남긴 채 사라지면 MenuBarAgent가 하나씩 치우는데, 하나를 치우고 자리를 다시 맞추면서 아직 남은 아이콘을 다시 그리려고 방금 꺼진 앱을 켠다. 다시 켜진 28번의 시스템 기록이 모두 이 순서였다. 창을 열지 않고 끌 때는 본 적이 없다. 화면 언어와는 상관없고, 설정 창이 열려 있으면 다른 앱을 앞에 두고 끄거나 앱을 숨긴 뒤 꺼도 다시 켜졌다
  - 설정 창을 연 채 끄기(macOS 27.0.1): 고치기 전 80번 가운데 12번 다시 켜짐 → 끝나기 직전에 아이콘 세 개를 빼고 0.15초 기다린 뒤 170번 가운데 0번(종료 요청·"종료" 단추·SIGTERM). 그 가운데 30번은 노치 기능을 켠 채 껐고, 음악 어댑터도 남지 않았다. macOS 26.7.3에서는 고치기 전에도 12번 가운데 0번
  - 빼기만 하고 바로 끝내면 80번 가운데 9번 다시 켜졌다. 빼 달라는 요청이 닿기 전에 앱이 사라진다. 그냥 잠들며(`Thread.sleep`) 기다리면 요청이 0.1초쯤 늦게 나가 여유가 거의 없고, 런루프를 돌리면 0.06초 안에 다 치워진다
  - `applicationShouldTerminate`에서 빼면 AppKit이 `NSStatusItem Preferred Position` 값을 지워서, macOS 26에서는 ⌘-끌기로 옮긴 자리를 잃는다(27은 MenuBarAgent가 따로 기억해서 그대로). `applicationWillTerminate`에서 빼면 지우지 않아, 끄고 켤 때도 "지금 다시 시작"을 누를 때도 두 버전 모두 그대로다
  - 강제로 끝내면(`kill -9`) 아이콘을 뺄 틈이 없다. 이때도 다시 켜지는지는 확인하지 않았다
- `open`은 부른 쪽의 환경 변수를 새 앱에 넘기는데, 한글이 든 값은 넘길 때마다 깨지면서 길이가 두 배가 된다(macOS 26.7.3). 자동 검사의 작업 이름을 한글로 지었더니(`GITHUB_WORKFLOW`) 앱을 17번 잇달아 다시 시작했을 때 1MB를 넘어 켜지지 않았다. Finder에서 켠 앱에는 그런 값이 없어 따로 막지 않는다. 앱을 껐다 켜는 시험을 만들 때는 작업 이름을 영어로 짓는다

---

## 계획에 반영할 것

1. **AI 사용량:** Claude는 토큰 만료 시 PTY `/usage`로 갱신·읽기. Codex는 `wham/usage` 우선, 창 구성은 요금제대로. **Gemini는 Antigravity로 대체할지 결정 필요**
2. **메뉴바 서랍:** 목록·실행은 손쉬운 사용 API(이동 불필요). macOS 27 기본 « 버튼과 우리 서랍의 관계(대체·함께 쓰기)를 다시 설계해야 함. 아이콘 이동(⌘ 끌기)은 3단계 시작 때 재검증
3. **노치:** Space 변경 알림마다 패널 위치 재설정
4. **블루투스:** 첫 호출은 메인 스레드 밖에서

---

## Windows 버전 — 확인 상태

> 2026-12-17 · 리눅스(Ubuntu 24.04) 클라우드 세션 · .NET SDK 10.0.116 · Wine 9.0. **실제 Windows에서는 아직 돌려 보지 못했다.**
> Wine은 Windows와 다르므로(아크릴·둥근 모서리·알림 영역·성능 카운터가 없거나 다름) "죽지 않고 그려지는지"만 본다. 방법은 [windows/README.md](../windows/README.md)

| 항목 | 판정 | 근거 |
|---|---|---|
| 리눅스에서 Windows용 빌드 | **가능** | `EnableWindowsTargeting`으로 경고·오류 0. `net10.0-windows`는 기본 대상 플랫폼 버전이 7.0이라 `SupportedOSPlatformVersion`은 쓰지 않음(더 높은 버전은 WinRT 참조 팩이 필요) |
| Core 테스트 | **가능** | 58개 통과: 사용량 파서(macOS판과 같은 샘플)·조회 흐름·알림 계획·측정 계산·창 위치·설정 저장 |
| Fluent 테마 색 리소스 | **가능** | 앱이 쓰는 키 15개가 라이트·다크·고대비 사전에 모두 있음(PresentationFramework.Fluent를 풀어서 확인) |
| 스냅숏 모드 | **가능(Wine)** | PNG 15장과 summary.txt를 만들고 종료 코드 0. Wine에는 Windows 글꼴(Arial)이 없어 WPF가 멈췄고, 리눅스 글꼴 사본의 이름을 바꿔 넣어 확인했다(실제 Windows에는 늘 있음) |
| 알림 영역 모드 켜기·끄기 | **가능(Wine)** | 켜진 상태로 25초, 두 번째 실행 → 켜져 있던 쪽이 사용량 창을 엶, `taskkill`(WM_CLOSE) → 종료 코드 0으로 꺼짐 |
| CPU 사용률 | **우회 필요** | Wine에는 `% Processor Utility` 카운터가 없어 CPU 카드가 "측정하는 중…"에 멈췄다 → `GetSystemTimes` 대체 계산을 넣음(카운터가 꺼졌거나 망가진 실제 PC에도 적용). Windows의 카운터 값은 미확인 |
| 프로세스 목록 | **가능(Wine)** | `NtQuerySystemInformation`으로 프로세스별 CPU를 읽음. Windows의 구조체 배치는 미확인 |
| 메모리·디스크 | **가능(Wine)** | 사용 중·커밋됨, C: 남은 공간. 캐시됨은 Wine에서 0 |
| GPU·네트워크·배터리 | **미확인** | Wine에서는 카운터·인터페이스·배터리가 없어 카드가 숨겨지는 것만 확인 |
| 알림 영역 아이콘 표시·클릭·아이콘 위치 | **미확인** | Wine의 알림 영역은 Windows와 달라 아이콘이 보이지 않았다 |
| 아크릴·둥근 모서리·창 위치 | **미확인** | Wine은 DWM 효과가 없음. 위치 계산은 테스트로 확인(작업 표시줄 아래·위·왼쪽·오른쪽, 자동 숨김, 150% 배율, 음수 좌표 모니터) |
| Windows 알림·방해 금지 | **미확인** | |
| 시작 프로그램 등록 | **미확인** | |
| Claude·Codex·Gemini·Antigravity 로그인 파일 | **미확인** | Windows 위치는 각 CLI 문서·외부 보고를 근거로 함(파일 맨 위 주석) |
| 성능(대기 CPU 0.5% 미만·메모리 100MB 미만) | **미확인** | `--metrics-detail`과 README의 PowerShell 명령으로 잰다 |
| 고대비·내레이터·동작 줄이기 | **미확인** | 고대비에서는 Fluent 시스템 색, 내레이터 이름은 넣어 둠 |

**이번 확인에서 찾아서 고친 것**(첫째는 Wine에서 보였고, 나머지는 Wine 확인을 준비하며 코드를 다시 읽다 찾음)
- 성능 카운터가 없으면 CPU 카드(와 그 안의 프로그램 목록)가 영영 안 뜸 → `GetSystemTimes` 대체
- 창에 포커스가 있을 때 Alt+F4를 누르면 창이 아예 닫혀 다시 못 엶 → 닫지 않고 숨김(앱이 끝날 때는 WPF가 그대로 닫음)
- 스냅숏이 실패하면 이유를 알 수 없음 → `error.txt`에 오류 종류와 위치를 남김

### Rust판 R2 — 알림 영역 앱 뼈대 (2026-12-19, 실제 Windows 11 Pro 10.0.26300)

> 같은 PC에서 C#판과 Rust판의 `--snapshot`을 차례로 돌려 `summary.txt`와 알림 영역 아이콘 그림(`tray-*.png`)을 비교했다. 앱은 직접 띄워서 확인했고, 마우스는 움직이지 않았다(메뉴는 알림 영역이 보내는 것과 같은 메시지를 창에 보내서 띄움).

| 항목 | 판정 | 근거 |
|---|---|---|
| 빌드(`x86_64-pc-windows-gnu`, `windows` 0.58) | **가능** | 릴리스 실행 파일 909KB. core 91개·app 2개 테스트 통과 |
| 실행 파일 리소스(매니페스트·버전 정보) | **우회 필요** | gnu 도구 모음에 리소스 컴파일러가 없어 `app/build.rs`가 COFF 오브젝트를 직접 만듦. 탐색기가 파일 설명 "Mactatus"·0.2.0.0을 읽고, 매니페스트(PerMonitorV2·지원 OS)도 실행 파일에서 다시 읽힘. 버전 정보가 없을 때는 알림 머리글이 "mactatus.exe"였다 |
| 한 번만 실행 | **가능** | 두 번째 실행은 켜져 있던 쪽에 알리고 바로 끝남(종료 코드 0), 첫 번째는 그대로 |
| 알림 영역 아이콘 두 개 | **가능** | `Shell_NotifyIconGetRect`로 두 아이콘(1·2) 모두 확인. Windows 11은 새 아이콘을 "숨겨진 아이콘"(^)에 먼저 둔다 |
| 아이콘 그림 | **가능** | C#판과 픽셀 차이 평균 0.5/255. 큰 차이는 숫자 글자의 가장자리 다듬기(WPF와 DirectWrite 차이)뿐이고 모양·위치는 같음 |
| 사용량 조회(Claude Code·Codex·Antigravity) | **가능** | 퍼센트·리셋 시각·참고 줄이 C#판과 같음. 첫 비교에서 Gemini 5시간 창의 리셋 시각만 달랐는데, 다시 돌리니 둘 다 같은 값(그사이 서버의 5시간 창이 새로 시작됨) |
| 시스템 측정 | **가능** | CPU·메모리·GPU·디스크·네트워크가 C#판과 같은 범위. 프로세스 목록(`NtQuerySystemInformation`의 문서에 없는 자리)도 실제 Windows에서 읽힘. 목록은 1초 측정 구간에 따라 바뀜 |
| CPU "사용자 0%" | **정상** | 이 PC는 커널 모드가 대부분이다: `Get-Counter`로 직접 읽어도 `% Privileged Utility`가 `% Processor Utility`와 거의 같음(16.2 / 16.3) |
| 오른쪽 클릭 메뉴 | **우회 필요** | 메뉴는 뜨지만 Win32 팝업 메뉴는 늘 밝은 색이다 → uxtheme.dll 비공식 함수(서수 135 `SetPreferredAppMode`, 104, 136)로 앱 모드(다크)를 따르게 함. 앞에 있던 창은 바뀌지 않음 |
| 한도 알림(풍선) | **가능** | Windows 알림으로 뜸("Antigravity Gemini · 주간 한도 93%"). 켤 때마다 기준을 넘은 한도를 한 번 알리는 것은 C#판과 같음. 머리글 아이콘은 빈 게이지로 나옴(실행 파일에 앱 아이콘이 없어서로 보임) |
| 끄기(바깥에서 보낸 WM_CLOSE) | **가능** | 5초 안에 꺼짐 |
| 대기 성능 | **가능** | CPU 한 코어의 약 0.03~0.05%(60초 동안 6천만 사이클, 30초 동안 0.016초), 작업 집합 33MB, 전용 12MB, 스레드 7~8개 |
| 배터리 | **미확인** | 이 PC(데스크톱)에는 배터리가 없음 |
| 왼쪽 클릭·두 번째 실행 때 아일랜드 펼치기, 방해 금지, 고대비 | **미확인** | 아일랜드(R3)·접근성(R6) 단계에서 |
### Rust판 R3 — 다이나믹 아일랜드 엔진 (2026-12-19, 실제 Windows 11 Pro 10.0.26300, 3840×2160 200%)

> 스냅숏 PNG를 열어 보고, 앱을 직접 띄워 화면 위쪽을 찍어 확인했다. 마우스는 움직이지 않았다(펼치기는 두 번째 실행으로, 키는 아일랜드 창에 키 메시지를 보내서).

| 항목 | 판정 | 근거 |
|---|---|---|
| 빌드·테스트 스크립트(cargo) | **가능** | `build.cmd`(→ `build\Mactatus\Mactatus.exe`, 972KB, 경고 0)·`test.cmd`(core 91개·app 2개 통과). 파일은 ASCII·CRLF |
| 스냅숏 PNG | **가능** | 5초 만에 종료 코드 0. `island-*` 10장(미니·한도 알림·AI 사용량·빈 상태·시스템 × 라이트·다크 바탕)과 `tray-*` 2장, `summary.txt` |
| 미니 | **가능** | 주 모니터 위쪽 가운데, 작업 영역 맨 위에서 8 아래. 314×72px(= 157×36). 사용량 고리·%와 CPU %가 측정마다(5초) 바뀜 |
| 켤 때 한도 알림 | **가능** | 미니가 6초 동안 "Antigravity Gemini · 주간 한도 93%"를 보여준 뒤 돌아감 |
| 두 번째 실행 → 펼치기, Esc → 접기 | **가능** | 1200×640px(= 600×320)로 펼쳐지고 키보드를 받음. Esc로 접히면 원래 앞에 있던 창으로 키보드가 돌아감 |
| 다른 창을 누르면 접힘 | **가능** | 펼친 동안 사용자가 다른 창을 누르자 접힘 |
| 대기 성능 | **가능** | 아일랜드 미니가 보이는 상태로 90초: CPU 한 코어의 0.087%(0.078초), 작업 집합 46MB, 전용 25MB. R2보다 늘어난 13MB는 아일랜드 그림판(Direct2D 소프트웨어)·글꼴 몫 |
| 마우스 올림·누름·휠, 알림 영역 아이콘 왼쪽 클릭, 시스템 탭을 실제 화면에서 | **미확인** | 마우스를 움직이지 않아서. 시스템 탭 모양은 스냅숏으로만 확인 |
| 전체 화면 앱일 때 숨기 | **미확인** | 셸 앱바 알림(ABN_FULLSCREENAPP)과 앞 창 바뀜 감시를 넣어 둠. 게임·동영상 전체 화면에서 확인 필요 |
| 동작 줄이기·고대비·화면 읽기 | **미확인** | Windows "애니메이션 효과"를 끄면 바로 바뀌고, 고대비면 시스템 색을 쓰게 해 둠. 확인은 R6 |

**이번 확인에서 찾아서 고친 것**
- 켠 서비스가 하나도 없을 때 AI 사용량 탭 제목 옆에 "불러오는 중…"이 계속 뜸 → 아무것도 묻지 않을 때는 숨김

### Rust판 R5.5~R5.7 — 휠 호출·알림·미리보기 탭 (2026-12-20, 실제 Windows 11 Pro 10.0.26300, 주 모니터 3840×2160 200%)

> 임시 프로필로 따로 띄운 Chrome(탭 12개)을 주 모니터에서 최대화하고, PowerShell에서 `SendInput`으로 마우스·키를 보내며 창 상태(크기·`WS_EX_TOPMOST`·z 순서·앞 창)와 화면 캡처로 확인했다. 같은 날 앞선 확인에서 찾은 문제(아래)를 고친 빌드다. 아일랜드 설정은 사용자 지정 테마·흰색·불투명도 20%, 요약 칸 CPU·RAM·GPU.

| 항목 | 판정 | 근거 |
|---|---|---|
| 핫존 안 Chrome 탭 클릭(화면 맨 위 0~4px) | **가능** | 핫존(가운데 400×8px = 200×4 DIP) 안 세 곳을 눌러 7·8·7번 탭이 차례로 선택됨 |
| 핫존 안 탭 끌기 | **가능** | 8번 탭을 같은 높이로 끌어 두 칸 왼쪽으로 옮겨짐. 창이 떨어져 나가지 않음 |
| 핫존 휠 아래 → 펼치기 | **가능** | 1200×729px로 펼쳐지고 맨 위·Chrome보다 위. 키보드는 Chrome 그대로. 첫 요약 칸이 CPU라 시스템 탭이 열림 |
| 핫존 밖 휠, 접힌 상태의 휠 위 | **가능** | 아일랜드는 반응 없고 Chrome이 받음 |
| 마우스가 벗어나면 접기 | **가능** | 약 1.6초 뒤 미니로 접히고 바탕화면 높이(Chrome 뒤)로 감. 접힌 요약이 탭 줄을 덮지 않음 |
| 접히는 애니메이션 | **가능** | 휠 위·Esc로 접을 때 창 크기를 2ms마다 기록: 1200×729px → 638×72px로 약 0.3초에 걸쳐 줄어드는 동안 맨 위에 있고, 크기가 1 DIP 안으로 들어온 0.43~0.45초에 바탕화면 높이로 내려감 |
| 단축키(Ctrl+Alt+I)·Esc | **가능** | 단축키로 맨 위에 펼치고 키보드를 받음. Esc로 접으면 키보드가 Chrome으로 돌아감. 단축키를 두 번 누르면 열었다 닫힘 |
| F11 전체 화면 | **가능** | 아일랜드가 숨고, 핫존 휠은 페이지 스크롤로 가며 단축키는 무시됨. F11을 풀면 다시 나타나 Chrome 뒤에 있음 |
| 알림(상태 팝업: Caps Lock) | **가능** | 최대화한 Chrome 위로 올라오고 키보드는 Chrome 그대로. 알림이 끝나자 곧바로 Chrome 뒤로 |
| 휠 → 펼침 위에 Chrome 탭 미리보기 카드 | **참고** | 탭 위에서 휠을 굴리면 Chrome의 탭 미리보기 카드(맨 위 창)가 펼친 아일랜드 위에 잠깐 겹침. 마우스를 옮기면 사라짐 |
| 바탕화면에서 마우스를 올려 펼치기 | **미확인(이번)** | 확인할 때 다른 창(터미널)이 아일랜드 자리를 덮고 있었음. 이전 빌드에서는 확인 |
| 글자 대비(반투명 사용자 테마) | **문제** | 글자색을 바탕색(흰색)만 보고 어둡게 정해서, 불투명도 20%면 어두운 배경(작업 표시줄·Chrome 탭 줄) 위 글자가 거의 안 보임(스냅숏·실제 화면). 배경 흐림이 없으니 불투명도와 뒤 배경을 함께 따져야 함 |
| 스냅숏 | **가능** | PNG 36장 + `summary.txt`, 종료 코드 0 |
| 테스트 | **가능** | core 105개·app 15개 통과 |
| 대기 성능 | **가능** | 60초: CPU 한 코어의 0.18%, 작업 집합 평균 64MB(최대 64.3), 전용 30MB(전용 작업 집합 22MB), 스레드 19개. 아일랜드가 다른 창에 가려져 GPU 카운터가 닫힌 상태. 앞선 확인(고치기 전): 대기 92.9MB, 조작 중 최대 110MB. 고친 뒤 조작 중 30초: CPU 0.21%, 평균 69MB |

**이번 확인에서 찾아서 고친 것**
- F11 전체 화면에서도 핫존 휠로 아일랜드가 열림: Chrome은 F11 중에도 최대화 표시(`IsZoomed`)를 유지하고, 같은 창에서 바뀌어 앞 창 바뀜·앱바 알림이 오지 않을 수 있음 → 최대화 표시가 있어도 작업 표시줄 자리까지 덮으면 전체 화면으로 보고(`fullscreen.rs`), 0.75초마다 다시 확인(여유 0.25초를 둔 타이머)
- 접은 직후 요약이 잠시 맨 위에 남아 탭을 덮음 → 접으면 바로 바탕화면 높이로
- 그 결과 접을 때 애니메이션이 안 보임(사용자 확인: 바로 창 뒤로 내려가고, 요약이 가려져 있었으면 아예 바로 작아짐) → 줄어드는 동안은 맨 위에 두고, 크기가 1 DIP 안으로 들어오면 내림(남은 출렁임은 창 뒤에서)
- 마우스를 올려 펼칠 때는 맨 위로 올리지 않았음 → 어떻게 펼치든 맨 위로
- 펼칠 때 열리는 탭이 늘 AI 사용량 → 미니에 보이던 것에 맞는 탭(요약 칸·알림·다운로드·음악). 여러 칸이면 누르거나 올린 칸, 휠·단축키는 첫 칸
- 요약이 다른 창 뒤에 가려져도 GPU 엔진 카운터를 계속 엶 → 요약이 실제로 보일 때(`WindowFromPoint`)만. 펼침을 닫으면 프로세스 목록 버퍼·이름 캐시를 놓고, 탐색기 미리보기·클립보드 썸네일은 그 탭이 보일 때만 읽음

### 2026-12-20 Windows 요약·테마 후속 검증

- Rust 테스트 124개 통과 (core 107, app 17). 배포 폴더와 release 실행 파일의 SHA-256 일치.
- 최대화한 Chrome 테스트 창에서 화면 위쪽 1px 지점 더블 클릭으로 탭 선택, 드래그로 순서 변경을 확인했다. 상단 휠로 시스템 미리보기에 대응하는 시스템 탭이 앞에 열렸다. 접은 뒤 탭 클릭이 가능했고 F11에서는 휠로 아일랜드가 열리지 않았다.
- 사용자 지정 흰색 바탕에 불투명도 20%를 설정했을 때의 가독성과 Liquid Glass 미리보기를 확인했다. AI 사용량과 날짜와 시계 프리셋을 확인한 뒤 Classic Black과 CPU·RAM·GPU로 복원했다.
- 최종 release에서 최대화된 Chrome 뒤에 접은 상태로 60.8초 동안 1초 간격으로 60회 측정했다. 작업 집합 평균 65.0 MiB (64.6~66.4), 프로세스 CPU 시간 변화는 측정 정밀도에서 0.000%였다. 기존 평균은 94.6 MiB, CPU 0.180%였다.
- 더블 클릭·드래그·시스템 탭 펼치기·F11을 포함한 30.4초 동안 작업 집합 평균 65.5 MiB, 최대 81.1 MiB, CPU 평균 0.976%였다. 기존 측정은 평균 96.4 MiB, 최대 110 MiB, CPU 0.873%였다. CPU는 논리 코어 하나를 100%로 계산했다. 열린 탭과 조작이 달라 활성 CPU의 직접 비교에는 한계가 있다.

### 2026-12-20 가려진 요약 호출과 알림 닫기

- 일반 테스트 127개 통과(core 108, app 19). 별도 실행한 Win32 창 테스트 1개도 통과했다. 재현 명령은 windows 폴더에서 `cargo test -p mactatus native_island_transitions -- --ignored --nocapture`.
- 실제 HWND와 Direct2D로 테스트 알림을 표시하고 창 처리기에 마우스 누름·놓기 메시지를 전달했다. 알림은 사라지고 상세 탭을 열지 않은 채 요약 높이로 돌아왔다. 커서 이탈과 복귀 타이머 이후 최상위 상태도 해제됐다.
- 요약 등장 중 반대 휠 메시지로 취소, 타이머 종료 시 시스템 탭으로 펼침 및 최상위 표시, 대기 상태 전환 시 취소를 확인했다. 테스트는 처리기에 메시지를 전달하고 경과 시간을 제어한다. 이번 빌드에서는 게임이 앞에 있어 실물 휠 입력, Chrome 탭 회귀 검사, 잠금 화면과 실제 전환의 시각적 평가는 진행하지 않았다.
- 이 PC에서 전용 VRAM, 디스크, 네트워크 계측값을 받았고 Liquid Glass의 Windows DWM 배경 창 생성·배치에 성공했다. 배경 흐림의 강도와 굴절은 검증하지 않았다.
- 저장 기록과 시각이 가까운 로컬 원본의 해시를 다시 계산해 연결하는 테스트를 통과했다. 같은 바이트라도 10초 이상 차이나면 연결하지 않는다. 캐시 한도 32 MiB는 보관 중인 파일·클립보드 썸네일 픽셀 기준이며 디코딩 작업 메모리와 렌더링 표면은 제외한다.
- 릴리스와 배포 실행 파일의 SHA-256 일치(E20231C0C79D4C109C859A0AAE9373B1C52B6637177B891FE8F3D6D68AB48C90). 게임 창이 앞에 있는 상태에서 30.4초간 1초 간격 30회 측정한 Mactatus 작업 집합은 평균 55.8 MiB, CPU는 논리 코어 하나 기준 평균 0.051%. 앞선 Chrome 측정과는 조건이 다르다.

### 휠 요약과 Liquid Glass 잔상 수정

- 이전의 240ms 후 자동 펼치기를 폐지했다. 일반 테스트 127개와 명시적으로 실행한 Win32 창 테스트 1개 통과. 호버 타이머와 자동 복귀 타이머가 실행돼도 포인터가 요약에 있으면 그대로 유지하고 클릭 후 시스템 탭이 열렸다. 동작 줄이기, 휠 반대 방향, 유휴 상태도 확인했다.
- 정지 시 DWM 배경 생성 성공. 펼치기·접기 시작 시 배경 창이 없고, 접은 후에도 남지 않는 것을 테스트했다. 배경 창 자체의 Windows 전환 효과를 비활성화했다.
- 릴리스에서 최대화한 별도 Chrome 테스트 창 상단 중앙에 휠 입력을 보냈다. 앱 핸들 수가 706에서 710으로 증가하고 약 5초 뒤 706으로 복귀했다. 창별 캡처에 별도 아일랜드가 포함되지 않아 합성 화면의 잔상 여부는 육안으로 확인하지 못했다.

### Liquid Glass 모서리 수정

- 정지 상태에서도 회색 직사각형이 비치는 사용자 화면을 확인했다. DWM 보조 창을 없애고 Direct2D 반투명 표면과 그라데이션 윤곽을 같은 창에 그린다. 배경 흐림은 비활성화됐다.
- 일반 128개 및 별도 Win32 창 테스트 1개 통과. 요약·알림·시스템 탭의 모서리 외부 알파 0과 내부 불투명도 70%를 100·125·150·200%에서 검사했다. 어두운 바탕에 합성한 200% 렌더링 결과도 확인했다. 실제 바탕화면 합성 캡처와 구분한다.

### Liquid Glass 실제 배경 흐림 복원 (HostBackdropBrush 둥근 클립)

- 기존 DWM 창 배경 대신 Windows Composition의 `HostBackdropBrush`를 `SpriteVisual`의 둥근 사각형 기하 클립 안쪽(외곽선보다 1px 안쪽)에만 표시하고, UI 스레드에서 `Compositor`와 `DispatcherQueue`를 재사용하도록 정리했다(`windows/app/src/island/blur.rs`).
- release 일반 테스트 128개(`mactatus-core` 108, `mactatus` 20) 통과. `cargo test -p mactatus --release native_island_transitions -- --ignored --nocapture`를 연속 2회 실행해 통과했다.
- 실제 DWM 합성(`glass_composition`): 줄무늬 배경 대비가 71 → 0으로 흐려지고, 배경 변경 시 왼쪽 31 / 오른쪽 102로 실시간 반영되며, 둥근 모서리 바깥 픽셀은 적용 전과 바이트 단위로 동일하고 `blur.clear()` 뒤 원복(20 / 255)된다. `System tab blur=true` 확인.
- 릴리스와 배포 실행 파일(`windows/build/Mactatus/Mactatus.exe`) SHA-256 일치(`DABE5D8B9D7490B07076648D537B447FAFD1ECC1BA9B6FFADBC75D5104FB234D`). Liquid Glass(불투명도 70%) 실행 화면에서 요약 알약 모서리 바깥에 회색 사각형이 없음을 확인했고, 정지 상태에서 `Mactatus.Island` 바로 뒤에 `Static` 블러 창(`noredir=True`)이 같은 크기(638×72px)로 정렬된다. 작업 집합 약 62MB.

### 화면 언어 (2026-12-23, Wine 9.0 · GitHub의 Windows Server 2025)

- 켜진 앱의 설정에서 언어를 고르면 다시 켜지 않아도 설정 창의 글자와 제목, 펼친 아일랜드, 내레이터가 읽는 창 이름이 바로 바뀐다. 네 언어를 차례로 골라 보고 "Windows 설정 따름"으로 되돌리는 것까지 확인했다(Wine).
- `register-identity.ps1`은 Windows PowerShell 5.1에서 표시 언어를 여섯 가지(한국어·영어·일본어·중국어 간체·중국어 번체·프랑스어)로 바꿔 실행했다. 뒤의 두 가지는 영어로 나오고, 등록과 지우기도 된다(Windows Server 2025).

### 앞으로 나오고 돌아가는 규칙 통일 (2026-12-25, Wine 9.0)

- 아일랜드 자리를 다른 창으로 덮어 두고 휠·Caps Lock·다운로드 시작을 일으켰다. 셋 다 덮은 창 앞으로 나왔다가 저절로 뒤로 돌아간다. 다운로드는 시작하고 2초쯤 뒤에 나와 3초 동안 보이고, "바뀐 내용 잠깐 보여주기"를 끄면 나오지 않는다.
- 올라가며 사라지는 동안 그 자리를 클릭하면 아래 창이 클릭을 받는다.
- 창 테스트 `native_island_front`가 휠·알림·바뀐 내용의 같은 순서, 되돌아 나오기, 밀린 카드 다시 보여주기, 바깥 클릭, 동작 줄이기, 화면 잠금, 늘 맨 위 설정을 확인한다. 커밋마다 도는 자동 검사에도 넣었다.
- Wine은 창을 맨 아래로 내려도 리눅스 화면 쪽 순서는 바꾸지 못해서, 다시 그리거나 마우스가 지나가면 창을 도로 위로 올린다. 그래서 순서는 앱이 내린 직후와 창 테스트로 판단했다.
- 확인하지 못한 것: 실제 Windows 11에서의 움직임, 유리 테마의 배경 흐림(`native_island_transitions`), 음악 앱의 새 곡(Wine에는 미디어 세션이 없다).

# Mactatus for Windows

[EN](#en) · [KR](#kr)

## EN

Mactatus puts system metrics, AI usage limits, music controls, downloads, notifications, clipboard history, a file tray and Bluetooth devices in a single panel at the top of your screen. The interface is available in English, Korean, Japanese and Simplified Chinese. It follows your Windows display language, and you can choose another one in **Settings → General → Display language**. Versions up to v0.2.2 are in Korean only.

### Run on Windows 11 x64

1. Download the Windows x64 ZIP from [Releases](https://github.com/Neon3579/Mactatus/releases). Extract the entire archive to a folder you plan to keep, then run `Mactatus.exe`. A short guide opens on the first start; reopen it from **Settings → General**.
2. The island normally stays behind your other windows. It comes to the front briefly when you scroll down at the top center of the main display, when a notification arrives, or when a new song or download starts, and then goes back. Click an item in the summary to open its tab, or click outside to collapse. Press **Ctrl+Alt+I** to toggle the island at any time. Hover over an icon to see its name. Right-click a tray icon and choose **Settings** for settings. To always see the island, turn off **Keep on the desktop** in **Settings → Dynamic Island**.
3. To see notifications from other apps, allow notification access when Windows asks. Preview cards fit the visible content, up to three body lines and 412×128 DIP. Cards close after five seconds, even while hovered, or later if you chose a longer notification time in the Windows accessibility settings. Swipe left, right or up to dismiss a card, or click to open its app. Turning previews off hides the title and body. Notification text stays in memory.

In **Settings → Summary**, select an AI service and set its limit below the slot. Choose **5-hour**, **Weekly** or **Auto (highest usage)**. The one-line summary shows the service name and percentage. A dash means the selected limit is unavailable.

### Optional real-time notification events

Run `register-identity.cmd` beside the EXE to register the Windows package identity. Keep the supporting files in place. Developer Mode uses the manifest directly. Otherwise, the Windows SDK tools MakeAppx and SignTool are required. The script signs a sparse package locally and may need administrator rights to add its certificate to the machine’s Trusted People store. It does not sign the EXE.

Run `register-identity.cmd -Uninstall` before moving or deleting the folder. Removing machine trust requires administrator rights. Both operations restart the app by default. Add `-NoRestart` to skip this.

### Build and test

Use stable Rust for `x86_64-pc-windows-gnu`. From the `windows` directory, run `build.cmd` to create `build\Mactatus\Mactatus.exe`, or `test.cmd` to run the Rust tests. The build also copies the license files next to the EXE; keep them there when you pass the app on. The registration script also detects this build layout. Settings are stored at `%APPDATA%\Mactatus\settings.json`.

Every push is tested and built on GitHub Actions ([check.yml](../.github/workflows/check.yml)). The license is [MIT with a non-commercial condition](../LICENSE).

## KR

[릴리즈](https://github.com/Neon3579/Mactatus/releases)에서 Windows x64 ZIP을 받아 계속 사용할 폴더에 전체 압축을 풀고 `Mactatus.exe`를 실행한다. 실시간 알림 등록이 필요하면 실행 파일 옆의 `register-identity.cmd`를 실행한다. 등록한 폴더를 옮기거나 지우기 전에 `register-identity.cmd -Uninstall`로 해제한다. 컴퓨터의 신뢰 저장소에서 인증서를 제거할 때는 관리자 권한이 필요하다.

macOS판 Mactatus를 Windows로 옮긴 앱이다. 화면 위쪽 가운데의 **다이나믹 아일랜드** 하나에 모든 기능을 모으고, 작업 표시줄 오른쪽(알림 영역)에 아이콘을 둔다. 결정 사항과 이유는 [PLAN.md 12장](../PLAN.md#12-windows-버전), 확인 상태는 [docs/spike-results.md](../docs/spike-results.md#windows-버전--확인-상태)에 있다.

> Rust로 만든다(PLAN.md 12장 R1~R7). 처음에 있던 C#·WPF판은 2026-12-22에 지웠고 git 기록(`0d34654`까지)에 남아 있다.

## 현재 기능

| 어디 | 하는 일 |
|---|---|
| 다이나믹 아일랜드 — 미니 | 기본 요약은 CPU·RAM·GPU 사용률. 최대 네 칸에 배터리나 Claude·Codex·Antigravity의 한도 사용률도 선택할 수 있다. 재생 중인 음악·받는 중인 파일이 있으면 그것. 새 곡이 나오거나 다운로드를 시작하면 잠깐 앞으로 나와 보여 준다. 잠깐 알림: 한도 알림, 다른 앱의 Windows 알림, 다운로드 끝남, 스크린샷, 블루투스 연결·끊김, Caps Lock·충전·에너지 절약·(켜면) 볼륨 |
| 다이나믹 아일랜드 — 펼침 | 탭: **AI 사용량**(서비스별 한도 막대·리셋까지 남은 시간, 새로 고침) · **시스템**(CPU 그래프·많이 쓰는 프로그램, 메모리, GPU·네트워크, 디스크, 배터리) · **알림**(알림 센터의 최근 알림) · **음악**(앨범아트·재생 위치·이전·재생·다음) · **다운로드**(받는 중·최근 파일) · **파일 트레이**(끌어 놓은 파일, 끌어서 꺼내기) · **클립보드**(최근 스크린샷 8장과 기록을 함께 검색, 누르면 다시 복사) · **블루투스**(연결된 기기·배터리). 설정에서 끈 기능의 탭은 없고, 블루투스 탭은 블루투스 어댑터가 있을 때만 |
| 알림 영역 아이콘 두 개 | AI 사용량 · 시스템 리소스(각각 설정에서 끌 수 있음). 누르면 그 탭으로 아일랜드를 펼치고(열려 있으면 접음), 오른쪽 클릭하면 메뉴(다이나믹 아일랜드 펼치기 · 지금 새로 고침 · 설정… · Mactatus 종료) |
| 설정 창 | 일반 · AI 사용량 · 시스템 리소스 · 다이나믹 아일랜드 · 요약 화면 · 테마 및 모양 · 알림 · 파일 및 미디어 · 클립보드. 아일랜드의 톱니바퀴를 누르면 현재 탭과 관련된 설정이 열린다. 변경 사항은 바로 저장된다. 일반 → 사용 안내에서 첫 실행 안내를 다시 볼 수 있다 |
| 화면 언어 | 한국어·영어·일본어·중국어(간체). 처음에는 Windows 표시 언어를 따르고(네 언어가 아니면 영어), 일반 → 화면 언어에서 바꾸면 다시 켜지 않아도 바로 바뀐다 |
| Windows 알림(풍선) | 한도 알림은 아일랜드에 띄우고, 띄울 수 없을 때(꺼짐·전체 화면·화면 잠김·이미 펼침·자동 알림 끔)만 Windows 알림으로 보낸다. 알림 영역 아이콘이 둘 다 꺼져 있으면 다음 조회 때 다시 시도한다 |

아일랜드 쓰는 법

- 처음 켜면 여는 방법을 알려 주는 **사용 안내**가 펼쳐진다. 마우스가 벗어나거나 다른 창을 눌러도 접히지 않는다. [시작하기]·Esc·단축키로 닫거나 다른 탭으로 넘어가면 다음부터 저절로 뜨지 않는다.
- 글자가 없는 버튼(탭·톱니·새로 고침 등)은 마우스를 0.5초 올려 두거나 Tab 키로 옮겨 가면 이름이 뜬다.
- 평소에는 바탕화면 바로 위, 다른 창 뒤에 있다. 앞으로 나오는 때는 네 가지다: 상단 휠, 알림, 바뀐 내용(새 곡·다운로드 시작), 펼치기. 가려져 있었으면 위에서 0.18초 동안 내려오고(펼칠 때는 커지며 나오고), 볼일이 끝나면 같은 길로 올라가며 사라진다. 올라가는 동안의 클릭은 아래 창이 받는다. 바탕화면에 보이고 있었으면 오르내리지 않고 그 자리에서 바뀐다. 늘 보이게 하려면 설정 → 다이나믹 아일랜드 → ‘바탕화면에 두기’를 끈다.
- **Ctrl+Alt+I**로 바로 펼치거나 접는다. 주 모니터 상단 중앙 200×4 DIP 안에서 휠을 내리면 요약이 나오고, 휠을 올리거나 다른 곳을 클릭하면 돌아간다. 쓰지 않으면 설정 시간(기본 5초) 뒤에 돌아간다. 나와 있는 알림도 같은 자리에서 휠을 올리면 돌아간다. 이 영역에 마우스를 옮기거나 클릭하는 것만으로 호출하지 않는다.
- 새 곡과 다운로드 시작은 3초 동안 보여 준다. 그 곡이나 영상을 보고 있거나(맨 앞 창의 제목으로 안다) 2초 안에 끝나는 다운로드면 나오지 않는다. 설정 → 알림 → ‘바뀐 내용 잠깐 보여주기’에서 끌 수 있다. 클립보드에 복사할 때는 너무 잦아서 나오지 않는다.
- 앞으로 나온 요약은 다른 창 위에 있으므로 마우스를 올려도 펼쳐지지 않는다. 원하는 항목을 클릭하면 해당 탭이 열린다.
- 펼치면 아일랜드가 맨 위에 있고, 기본 설정에서는 접힘 애니메이션이 끝나면 작업 창 뒤로 돌아간다. Windows 알림 카드는 마우스를 올려 두어도 5초 뒤 닫힌다. Windows 설정 → 접근성 → 시각 효과에서 알림을 더 오래 보기로 했으면 그 시간만큼 보여 준다. 좌우 또는 위로 밀면 기록을 남기고 카드만 닫으며, 클릭하면 해당 앱을 연다. 보던 카드가 다른 종류의 알림이나 Caps Lock 표시에 밀리면 그것이 끝난 뒤 이어서 보여 준다. 일반 요약의 클릭·마우스 올림은 가리킨 항목, 단축키는 현재 미리보기(알림·다운로드·재생 중인 미디어·첫 요약 항목)에 맞는 탭을 연다.
- 설정 → 요약 화면에서 시스템·노트북·AI 사용량·CPU와 메모리·날짜와 시계 프리셋을 고르거나 직접 네 칸을 구성한다. 시계는 PC의 현지 시각을 24시간제로 보여 주고, 날짜는 월/일 순서다. VRAM은 전용 메모리 사용량, 디스크는 시스템 볼륨 사용률, ↓↑는 송수신 합산 속도다. 음악을 한 칸에 지정하면 재생 중에도 나머지 항목이 유지된다. 설정 미리보기의 숫자는 예시다.
- 요약 항목에 AI 서비스를 선택하면 바로 아래에서 해당 서비스의 한도 기준을 자동·5시간·주간 중에 고를 수 있다. 자동은 사용률이 가장 높은 한도를 선택한다. 기준은 서비스별로 저장하고 요약에는 서비스 이름과 사용률만 한 줄로 보여 준다. 선택한 기간의 데이터가 없으면 —로 표시한다.
- 바탕화면에 보이는 요약에 0.2초 마우스를 올리거나 눌러 펼친다. 마우스가 벗어나면 0.4초 뒤 접는다. 키보드로 열었거나 메뉴 사용 중이면 유지한다. 펼친 상태에서 바깥을 클릭하면 즉시 접히고 클릭한 창이 입력을 받는다. 메뉴와 파일 끌기 중에는 접히지 않는다.
- 상단 휠 호출을 끄면 아일랜드의 알림 자동 표시와 바뀐 내용 보여주기도 꺼진다. 바깥 클릭으로 접기는 계속 동작한다. 키보드와 알림 영역 아이콘은 계속 쓸 수 있다. Windows 알림 카드는 내용과 줄바꿈에 따라 최대 412×128 DIP까지 커지고 본문은 세 줄까지 표시한다. Windows 알림 미리보기를 끄면 자동 표시에는 앱 이름만 보인다. 설정 → 알림 → ‘Windows 배너 숨기기’를 켜면 알림을 읽을 수 있는 동안 앱별 배너를 숨긴다. 알림 센터와 소리 설정은 유지한다.
- 클립보드에서 카드·목록을 전환하고 종류별로 거른다. 키보드로 열었을 때 Ctrl+F로 검색하고 화살표 키로 항목을 이동한다. Space로 미리보기를 열고 Esc로 닫는다. 고정하지 않은 기록을 한꺼번에 지울 때는 그 자리에서 한 번 묻는다. 기록을 지워도 스크린샷 원본은 남는다. 최근 스크린샷과 10초 미만 차이로 복사한 동일 파일은 한 장으로 표시하고, 우클릭으로 원본 폴더를 연다. 스크린샷 파일의 휴지통 이동은 파일 우클릭 메뉴에서 별도로 실행한다.
- 테마 및 모양에서 배경색·강조색과 불투명도를 지정할 수 있다. 밝거나 어두운 바탕 위에서도 글자를 읽을 수 있도록 표시할 때 불투명도와 글자색을 보정한다. Liquid Glass는 반투명 표면과 반사 테두리를 그린다. 지원되는 Windows 11에서는 Windows 합성기로 아일랜드의 둥근 윤곽 안쪽에 실시간 배경 흐림을 적용한다. 유리 테마는 배경 밝기에 맞춰 글자색을 정하려고 창 아래 한 줄에서 8개 지점의 밝기를 읽는다. 화면 이미지를 저장하거나 전송하지 않는다. 고대비·절전 중이거나 블러를 사용할 수 없으면 배경 효과를 생략한다. 굴절은 지원하지 않는다.
- 알림 영역 아이콘·메뉴·두 번째 실행으로 열면 키보드로 다룰 수 있다: Tab·Shift+Tab(이동), Ctrl+Tab 또는 탭 단추에서 ←·→(탭 바꾸기), Enter·스페이스(누르기), Esc(접기). 접으면 원래 쓰던 창에 키보드를 돌려준다
- 휠로 펼침 내용을 위아래로 움직인다(내용이 높이 480을 넘을 때)
- 파일을 아일랜드로 끌어 오면 파일 트레이에 담긴다. 트레이·스크린샷·다운로드의 파일은 끌어서 다른 앱에 놓거나 오른쪽 클릭(열기·폴더에서 보기·복사·휴지통 등). 휴지통에 넣을 수 없는 파일(네트워크 드라이브, 휴지통보다 큰 파일 등)은 완전히 지우기 전에 Windows가 묻는다
- 전체 화면 앱(게임·동영상·발표)이 주 모니터를 덮으면 숨는다
- 오른쪽 클릭: 알림 영역 아이콘과 같은 메뉴. 펼침 오른쪽 위의 톱니 단추는 보고 있던 탭에 맞는 설정 화면을 연다
- 눌러도 다른 창의 키보드를 빼앗지 않고, 작업 표시줄·Alt+Tab에 나오지 않는다
- Windows의 "애니메이션 효과"를 끄면 용수철 움직임 없이 바로 바뀐다. 고대비 테마면 Windows가 정한 색을 쓴다

다른 앱의 Windows 알림을 아일랜드에 보여주려면 처음 한 번 Windows가 묻는 **알림 접근**을 허용해야 한다(설정 → 개인 정보 및 보안 → 알림). 기본적으로 Windows 배너도 표시된다. 설정 → 알림 → ‘Windows 배너 숨기기’에서 앱별 배너를 숨길 수 있다. 알림 내용은 메모리에서만 쓰고 저장·기록하지 않는다.

실시간 알림 이벤트를 사용하려면 빌드 후 `windows\register-identity.cmd`로 외부 위치 패키지를 선택적으로 등록한다. 개발자 모드에서는 매니페스트를 직접 등록한다. 서명 방식에는 Windows SDK가 필요하며 처음에는 로컬 서명 인증서를 신뢰하도록 관리자 권한이 필요할 수 있다. 등록을 해제하려면 `register-identity.cmd -Uninstall`을 실행한다. 두 작업 모두 기본적으로 앱을 다시 시작하며 `-NoRestart`로 재시작을 건너뛸 수 있다.

아직 없는 것: 접근성 마무리(화면 읽기 프로그램, R6), 시스템 탭의 프로그램 아이콘(지금은 같은 모양의 아이콘). 설정은 `%APPDATA%\Mactatus\settings.json`을 쓴다(예전 C#판이 만든 파일도 그대로 읽는다). 이 파일이 없으면 처음 켠 것으로 보고 사용 안내를 띄운다.

## 필요한 것

- **Windows 11 x64**(대상). Windows 10에서도 켜지지만 모양은 맞추지 않았다
- rustup의 stable **`x86_64-pc-windows-gnu`** 도구 모음(Visual Studio는 필요 없음). 외부 크레이트는 `windows` 0.58뿐이다(0.59부터는 gnu 도구 모음으로 연결이 안 된다)

## 빌드·실행·테스트

`windows` 폴더에서 실행한다.

```bat
build.cmd
```

`build\Mactatus\Mactatus.exe`가 만들어진다(`build.cmd debug`로 디버그 빌드). 옆에 라이선스 파일(`LICENSE.txt`, `THIRD-PARTY-NOTICES.txt`)도 같이 넣는다. 릴리즈 ZIP에 그대로 담는다. 저장소 경로의 한글(`문서`) 때문에 MinGW 링커가 결과 파일을 못 만들어서, 빌드는 `%LOCALAPPDATA%\mactatus-target`에서 하고 실행 파일만 복사해 온다. rustup의 `self-contained` 폴더(dlltool·링커)도 PATH에 넣어 준다. 다른 MinGW(Strawberry Perl, MSYS2 등)가 깔려 있어도 Rust에 들어 있는 것만 쓰게 한다.

```bat
run.cmd
```

빌드한 뒤 켜져 있는 Mactatus를 정중하게 끄고(WM_CLOSE, 2초 뒤에도 남아 있으면 강제로) 새로 띄운다.

```bat
test.cmd
```

core 테스트(사용량 파서·조회 흐름·알림 계획, 측정 계산, 설정·설정 화면 항목, 단축키, 아일랜드 규칙)와 app 테스트를 돌린다. `test.cmd layout`처럼 이름 일부를 주면 그 테스트만 돌린다. 사용량 파서 테스트는 macOS판과 같은 샘플(`Packages/UsageKit/Tests/UsageKitTests/Fixtures`)을 쓴다.

커밋을 올리면 GitHub Actions([check.yml](../.github/workflows/check.yml))가 Windows Server에서 이 테스트와 창 테스트, clippy, 빌드, 스냅숏, 켜고 끄기를 돌린다. 결과는 커밋 옆의 ✓·✕로 보이고, 화면 그림은 그 실행의 Artifacts(`windows-screens`)에서 받는다. 창 테스트는 창을 실제로 띄우므로 평소의 `test.cmd`에서는 건너뛴다. 배경 흐림을 화면에서 확인하는 `native_island_transitions`는 GitHub의 Windows가 흐림을 그리지 않아 Windows 11 PC에서만 돌린다:

```bat
test.cmd -- --ignored --test-threads=1
```

직접 cargo를 부를 때(PowerShell):

```powershell
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\mactatus-target"
$env:PATH = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;$env:PATH"
$env:RUSTFLAGS = '-C link-self-contained=yes'
cargo build -p mactatus --release        # → %LOCALAPPDATA%\mactatus-target\release\mactatus.exe
cargo test -p mactatus-core -p mactatus
```

`app/build.rs`가 앱 매니페스트(`app/mactatus.manifest`)와 버전 정보(파일 설명 "Mactatus")를 리소스 오브젝트로 직접 만들어 넣는다(gnu 도구 모음에는 리소스 컴파일러가 없음).

| 실행 방법 | 하는 일 |
|---|---|
| `Mactatus.exe` | 앱. 끄려면 오른쪽 클릭 → "Mactatus 종료" 또는 `taskkill /pid <pid>`(WM_CLOSE). 이미 켜져 있으면 그쪽 아일랜드를 펼치고(아일랜드를 꺼 두었으면 설정 창을 열고) 끝난다 |
| `Mactatus.exe --settings` | 설정 창을 연다(이미 켜져 있으면 그쪽에서) |
| `Mactatus.exe --snapshot <폴더> [--lang ko\|en\|ja\|zh-Hans]` | 아래 "화면 확인" |
| `Mactatus.exe --metrics-detail` | 아래 "성능 확인" |

## 새 버전 올리기

릴리즈 ZIP은 PC가 아니라 GitHub의 Windows에서 만든다. PC의 경로가 실행 파일에 섞이지 않고, 늘 같은 시험을 거쳐 올라간다.

1. `Cargo.toml`과 `app\identity\AppxManifest.xml`(뒤에 `.0`을 붙인 네 자리)의 버전을 올리고, `build.cmd`를 한 번 돌려 `Cargo.lock`도 맞춘다.
2. `releases\v<버전>.md`에 설명 글을 쓴다. 앞 버전의 글을 복사해 바뀐 점과 버전 번호를 고치면 된다.
3. `main`에 합친 뒤 Actions 탭의 [Windows 릴리즈](https://github.com/Neon3579/Mactatus/actions/workflows/release.yml)에서 **Run workflow**를 누른다(브랜치는 `main`).

그러면 [release.yml](../.github/workflows/release.yml)이 테스트와 빌드를 하고 ZIP을 만든다. 그 ZIP을 풀어 켜고 끄기, 실시간 알림 등록과 해제까지 해 본 뒤 태그와 릴리즈를 만든다. 버전이 서로 다르거나, 설명 글이 없거나, 이미 올린 버전이면 아무것도 올리지 않고 멈춘다.

## 화면 확인(스냅숏)

```bat
build\Mactatus\Mactatus.exe --snapshot snapshots
```

한 번 조회·측정한 뒤 화면을 열지 않고 아래 파일을 만들고 끝난다(2배 배율 PNG, 라이트·다크 바탕). 화면 언어는 설정을 따르고, 끝에 `--lang en`처럼 붙이면 그 언어로 그린다. 글자를 고쳤으면 네 언어로 모두 그려 넘치거나 잘리는 곳이 없는지 본다.

| 파일 | 내용 |
|---|---|
| `island-compact-*.png` | 아일랜드 미니(기본 CPU·RAM·GPU) |
| `island-flash-*.png` | 한도 알림 예시 |
| `island-usage-*.png`, `island-usage-empty-*.png` | AI 사용량 탭, 표시할 서비스가 없을 때 |
| `island-notification-*.png` | Windows 알림 본문 예시 |
| `island-system-*.png` | 시스템 탭 |
| `island-downloads-*.png` · `island-clipboard-list-*.png` · `island-tray-*.png` · `island-clipboard-*.png` · `island-bluetooth-*.png` | 기능 탭(예시 파일·기기) |
| `island-compact-download-*.png` | 받는 중인 파일을 보여주는 미니 |
| `island-guide-*.png` · `island-tip-*.png` · `island-clipboard-clear-*.png` | 사용 안내 · 버튼 이름 · 클립보드 지우기를 묻는 모습 |
| `settings-{general,usage,system,island,summary,appearance,notifications,files,clipboard}-{light,dark}.png` | 설정 창 아홉 화면(1배율, 쪽 전체). 지금 설정 파일의 값으로 그리고, 자동 실행은 꺼진 것으로 그린다 |
| `tray-*.png` | 알림 영역 아이콘 모음(게이지 4단계·숫자, 그래프·숫자·칩) |
| `summary.txt` | 조회·측정 결과 요약과 알림 영역 아이콘 값. 토큰·이메일·IP 주소는 넣지 않는다 |

아일랜드의 라이트·다크 스냅숏은 선택한 테마를 유지하고 뒤에 깔린 바탕색만 바꾼다. 측정을 몇 번만 하므로 CPU 그래프는 오른쪽 끝에 조금만 그려진다.

## 성능 확인

켠 뒤 12초쯤 지나서 PowerShell로 60초 동안의 CPU 사용률(한 코어 기준, macOS판의 `ps`와 같은 기준)과 메모리를 잰다.

```powershell
.\measure.ps1 -Seconds 60 -CheckIsland
```

스크립트는 앱 전체의 CPU 시간 차이를 실제 경과 시간으로 나눈다. 작업 집합(물리 메모리에 올라온 공유·전용 페이지)과 전용 바이트(프로세스 전용으로 커밋한 메모리)는 1초 간격으로 평균과 최댓값을 구한다. `-CheckIsland`는 측정 중 창이 숨거나 높이가 2픽셀 넘게 달라지면 중단한다. 숨김 상태를 잴 때는 이 옵션을 뺀다.

- 대기 중(아일랜드 미니): 목표 CPU 0.5% 미만, 메모리 100MB 미만. 5초(에너지 절약 중 10초)마다 CPU·메모리와 선택한 GPU·배터리를 재고, 화면이 잠기거나 꺼지거나 절전이면 멈춘다. 전체 화면 앱 때문에 아일랜드가 숨고 시스템 아이콘도 꺼져 있으면 재지 않는다
- 기능 모듈은 바뀔 때만 일한다: 폴더(다운로드·스크린샷)는 ReadDirectoryChangesW, 클립보드는 클립보드 리스너, 음악은 미디어 세션 이벤트, 블루투스는 장치 알림. 실시간 알림 이벤트가 연결되면 주기적으로 목록을 읽지 않는다. 연결되지 않으면 알림 배너 표시와 알림 탭 열기에 맞춰 갱신하며, 평소에는 5분마다 확인한다. 설정 → 알림 → ‘Windows 배너 숨기기’를 켜면 실시간 연결이 없을 때 2초마다 확인한다. Windows 11의 앱별 ShowBanner 값만 변경한다(비공식). 시스템·보안·시계 등 일부 발신자는 제외하며 새 발신자는 첫 알림 이후 적용될 수 있다. 옵션 해제나 정상 종료 시 원래 값을 복원하고 비정상 종료 시 다음 실행 때 복원한다.
- `Mactatus.exe --metrics-detail`: 시스템 탭을 펼친 것처럼 1초마다 전부 잰다

## 읽는 것·저장하는 것

- 설정: `%APPDATA%\Mactatus\settings.json`
- 자동 실행: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`의 `Mactatus` 값(설정 창에서 켤 때만 만든다). Windows 설정의 "시작 앱"에서 꺼 둔 경우(`...\Explorer\StartupApproved\Run`)는 바꾸지 않고 그 화면만 열어 준다
- 클립보드 기록: `%LOCALAPPDATA%\Mactatus\Clipboard`(Windows 데이터 보호 API로 암호화, 이 사용자만 풀 수 있음). 비밀번호 관리자가 "기록하지 말라"고 표시한 내용은 저장하지 않는다. 설정 창 → 클립보드 → "모두 지우기"로 지운다
- 파일 트레이: `%LOCALAPPDATA%\Mactatus\Tray`(목록 `tray.json`, 복사본을 만들도록 했으면 `Files`)
- 다른 앱의 알림: 알림 센터에서 읽어 메모리에서만 쓴다(저장·기록하지 않음)
- Claude CLI로 다시 읽을 때 쓰는 빈 작업 폴더: `%LOCALAPPDATA%\Mactatus\ClaudeProbe`
- **읽기만** 하는 파일: `%USERPROFILE%\.claude\.credentials.json`, `%USERPROFILE%\.codex\auth.json`(`CODEX_HOME`이 있으면 그 폴더), `%USERPROFILE%\.gemini\oauth_creds.json`, `%USERPROFILE%\.gemini\antigravity\daemon\*.json`
- 토큰은 메모리에서만 쓰고 `api.anthropic.com`, `chatgpt.com`, `cloudcode-pa.googleapis.com`, `oauth2.googleapis.com`과 이 PC의 Antigravity(`127.0.0.1`)에만 보낸다. 텔레메트리 없음

비공식 API·경로를 쓰는 파일(맨 위 주석에 "비공식"과 확인한 버전): 사용량 조회(`app/src/usage/*`, `core/src/usage/*`), 프로세스별 CPU(`core/src/metrics/process.rs`), 메뉴 다크 모드(`app/src/menu_theme.rs`, uxtheme.dll 서수 135·104·136), 다른 앱의 알림 읽기(`app/src/modules/notifications.rs`: 패키지 없는 앱에서 UserNotificationListener를 쓰고, 알림 배너 창이 나타나는 것을 보고 다시 읽음), 블루투스 배터리(`app/src/modules/bluetooth.rs`: 문서에 없는 장치 속성).

## 폴더

```
windows/
├─ Cargo.toml                Rust 작업 공간(core · app)
├─ build.cmd · run.cmd · test.cmd
├─ releases/                 릴리즈 설명 글(버전마다 하나)
├─ core/                     Windows API 없는 부분(어디서나 cargo test)
│  └─ src/                   사용량 파서·조회·알림 계획, 측정 계산·표시 형식, 설정·설정 화면 항목(settings_ui),
│                            단축키 글자, 아일랜드 규칙(크기·앞으로 나오는 시간·사용 안내·음악·다운로드·트레이·클립보드·블루투스),
│                            화면 글자의 번역(i18n, 번역표는 i18n/tables)
└─ app/                      Win32 앱
   ├─ build.rs · mactatus.manifest     실행 파일 리소스
   └─ src/
      ├─ app.rs                         숨은 메시지 창 · 알림 영역 · 조회·측정·아일랜드·모듈·설정 연결 · 단축키
      ├─ island/                        다이나믹 아일랜드
      │  ├─ mod.rs                      창 만들기 · 앱이 부르는 것 · 창 메시지와 타이머 나누기 · 탭 바꾸기
      │  ├─ front.rs                    앞으로 나오고 돌아가는 규칙(휠·알림·바뀐 내용·펼치기 공통)
      │  ├─ place.rs · motion.rs        자리와 높이(바탕화면/맨 위)·전체 화면 숨김 · 용수철과 장면
      │  ├─ paint.rs · flash.rs         크기 재기와 그리기(레이어드 창·스냅숏) · 일시 알림
      │  ├─ pointer.rs · keyboard.rs    마우스와 끌어 놓기 · 단축키·포커스·검색 글자
      │  ├─ view.rs · ui.rs             미니·펼침 배치, 색·단추·막대·고리·그래프
      │  ├─ *_tab.rs                    탭 화면(사용량·시스템·알림·음악·파일(다운로드·트레이)·클립보드(스크린샷 포함)·블루투스)과 사용 안내
      │  ├─ drop.rs                     파일 끌어 놓기(OLE) → 파일 트레이
      │  └─ fullscreen.rs               전체 화면 앱 감지
      ├─ modules/                       기능 모듈: 알림(비공식)·음악·상태·다운로드·트레이·스크린샷·클립보드·블루투스(배터리 비공식),
      │                                 폴더 지켜보기(watch.rs) · 파일 아이콘·미리보기(icons.rs)
      ├─ settings_window.rs · autostart.rs  설정 창(Direct2D로 직접 그림) · 자동 실행(HKCU Run)
      ├─ language.rs                    화면 언어 정하기(설정 → Windows 표시 언어)
      ├─ tray.rs · tray_icons.rs        Shell_NotifyIcon · 아이콘 그림(게이지·숫자·그래프·칩)
      ├─ usage/ · http.rs · process.rs  서비스별 조회 · WinHTTP · 명령 실행(작업 개체)
      ├─ metrics/                       PDH 카운터 · 배터리 · 네트워크 · 측정 스레드
      ├─ gfx.rs · theme.rs · image.rs   Direct2D(소프트웨어)·DirectWrite · 다크·라이트·고대비 · PNG 저장(WIC)
      ├─ clip.rs · shell.rs · com.rs    클립보드 · 탐색기에 맡기는 일(열기·휴지통·끌어서 꺼내기) · 콜백용 COM 객체(손으로 만듦)
      ├─ spring.rs · zones.rs · win.rs  용수철 움직임 · 시간대 · 작은 Win32 도우미
      └─ snapshot.rs · menu_theme.rs    --snapshot · 메뉴 다크 모드(비공식)
```

## 개발 규칙(macOS판 규칙에 더해)

- 화면은 Direct2D 소프트웨어 렌더링 + DirectWrite로 직접 그린다(GPU 장치를 만들지 않는다)
- 아일랜드는 Classic Black이 기본이고 테마를 바꿀 수 있다. 그 밖의 색은 Windows 설정(다크·라이트·고대비·강조 색)에서 가져온다. 예외는 상태 색상 3개(초록 정상 / 노랑 70% 이상 / 빨강 90% 이상)
- Windows API가 필요 없는 계산은 core에 두고 테스트한다
- 화면 글자는 코드에 한국어로 적어 `t!`로 감싸고(나중에 보여줄 글자는 `msg!`), 번역은 `core/src/i18n/tables`에 한국어·영어·일본어·중국어 간체를 한 줄에 나란히 적는다. 번역표에 없는 글자나 이름이 다른 자리 표시는 컴파일 오류가 나고, 감싸지 않은 한국어와 쓰지 않는 번역은 core 테스트가 찾는다. 자세한 쓰는 법은 `core/src/i18n/mod.rs` 맨 위에 있다
- `.cmd` 파일은 ASCII만 쓴다(한국어 코드 페이지의 cmd.exe가 UTF-8을 잘못 읽는다). 줄 끝은 CRLF(`.gitattributes`)
- 비공식 경로(사용량 API, `NtQuerySystemInformation`의 문서에 없는 자리 등)는 파일 맨 위에 "비공식"과 확인한 버전을 적는다

## 라이선스

[MIT에 비상업 조건을 붙인 라이선스](../LICENSE). 다른 사람이 만든 부분은 [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md)에 적는다.

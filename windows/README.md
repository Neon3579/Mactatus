# Mactatus for Windows

macOS판 Mactatus의 ① AI 사용량과 ② 시스템 리소스를 Windows 알림 영역(작업 표시줄 오른쪽 아이콘 모음)으로 옮긴 앱이다. 결정 사항과 이유는 [PLAN.md 12장](../PLAN.md#12-windows-버전), 확인 상태는 [docs/spike-results.md](../docs/spike-results.md#windows-버전--확인-상태)에 있다.

| 아이콘 | 누르면 | 오른쪽 클릭 |
|---|---|---|
| AI 사용량(원형 게이지 또는 숫자) | Claude Code·Codex·Gemini(안 되면 Antigravity) 한도와 리셋 시각 | 지금 새로 고침 · 설정… · 종료 |
| 시스템 리소스(CPU 그래프·숫자·칩 모양) | CPU(코어·많이 쓰는 프로그램)·메모리·GPU·네트워크·디스크·배터리 | 같은 메뉴 |

macOS판에서 빠진 것: 노치 허브(Windows에는 노치가 없음), 메뉴바 서랍(Windows는 "숨겨진 아이콘"이 원래 있음), 음악·클립보드·블루투스(Windows 기본 기능: 미디어 컨트롤, Win+V, 빠른 설정).

처음 켜면 두 아이콘이 작업 표시줄의 숨은 아이콘(^) 안에 들어가 있다(Windows 11이 새 아이콘을 그렇게 둔다. 앱이 바꿀 수 없다). 늘 보이게 하려면 설정 → 개인 설정 → 작업 표시줄 → 기타 시스템 트레이 아이콘에서 Mactatus를 켜거나, ^ 안의 아이콘을 작업 표시줄로 끌어 놓는다. Mactatus를 한 번 더 실행하면 아이콘을 누르지 않아도 사용량 창이 열린다.

## 필요한 것

- **Windows 11**(대상). Windows 10에서도 켜지지만 모양(둥근 모서리·아크릴)은 맞추지 않았다
- **.NET 10 SDK**(x64): 빌드에 필요하고, 실행에 필요한 .NET 10 Desktop Runtime도 함께 설치된다
- NuGet 패키지는 쓰지 않는다(외부 의존성 없음)

## 빌드·실행·테스트

`windows` 폴더에서 실행한다.

```bat
build.cmd
```

`build\Mactatus\Mactatus.exe`가 만들어진다(`build.cmd Debug`로 디버그 빌드).

```bat
run.cmd
```

켜져 있는 Mactatus를 `--quit`으로 끄고(10초 뒤에도 남아 있으면 강제로) 빌드한 뒤 새로 띄운다.

```bat
build\Mactatus\Mactatus.exe --quit
```

켜져 있는 Mactatus에 끄라고 보내고(숨은 메시지 창에 WM_CLOSE) 꺼질 때까지 10초 기다린다. 꺼졌거나 켜져 있지 않았으면 종료 코드 0, 아직 켜져 있으면 1. 알림 영역 아이콘이 깨끗하게 사라진다(강제로 끄면 마우스를 올릴 때까지 남는다). `/f` 없는 `taskkill`로는 실제 Windows에서 꺼지지 않을 때가 있었다. 그래서 앱은 메시지 창뿐 아니라 숨어 있는 사용량·시스템 창으로 온 WM_CLOSE도 끄라는 뜻으로 받는다(숨은 창은 사람이 닫을 수 없으므로).

```bat
test.cmd
```

Core 테스트(파서·조회 흐름·측정 계산·창 위치·설정 저장)를 돌린다. `test.cmd Layout`처럼 이름 일부를 주면 그 테스트만 돌린다. 사용량 파서 테스트는 macOS판과 같은 샘플(`Packages/UsageKit/Tests`)을 쓴다.

## 화면 확인(스냅숏)

```bat
build\Mactatus\Mactatus.exe --snapshot snapshots
```

한 번 조회·측정한 뒤 알림 영역을 열지 않고 아래 파일을 만들고 끝난다(2배 배율 PNG, 라이트·다크).

| 파일 | 내용 |
|---|---|
| `usage-*.png`, `usage-empty-*.png` | AI 사용량 창, 표시할 서비스가 없을 때 |
| `system-*.png` | 시스템 리소스 창 |
| `settings-{general,usage,system}-*.png` | 설정 창 세 쪽 |
| `tray-*.png` | 알림 영역 아이콘 모음(게이지 4단계·숫자, 그래프·숫자·칩) |
| `summary.txt` | 조회·측정 결과 요약(토큰·이메일·IP 주소는 넣지 않음) |
| `error.txt` | 실패했을 때만: 오류 종류와 위치(파일 경로가 들어갈 수 있음) |

아크릴 배경은 PNG에 담기지 않아 그 기본색으로 칠한다.

## 성능 확인

```bat
build\Mactatus\Mactatus.exe --metrics-detail
```

시스템 리소스 창이 열린 것처럼 1초마다 전부 잰다. 켠 뒤 12초쯤 지나서 PowerShell로 60초 동안의 CPU 사용률(한 코어 기준, macOS판의 `ps`와 같은 기준)과 메모리를 잰다.

```powershell
$p = Get-Process Mactatus; $a = $p.TotalProcessorTime; Start-Sleep 60; $p.Refresh(); "CPU {0:N2}% · 메모리 {1:N0}MB" -f (($p.TotalProcessorTime - $a).TotalSeconds / 60 * 100), ($p.WorkingSet64 / 1MB)
```

목표: 대기 중 CPU 0.5% 미만, 메모리 100MB 미만. 창이 닫혀 있으면 5초(에너지 절약 중 10초)마다 CPU·메모리만 재고, 화면이 잠기거나 꺼지거나 절전이면 멈춘다.

## 기록 남기기

```bat
build\Mactatus\Mactatus.exe --log mactatus.log
```

앱의 기록(켜짐·꺼짐과 그 이유, 자세한 측정 시작, 조회·측정 실패)을 이 파일에도 덧붙인다. 줄마다 시각, `INFO`/`ERROR`, 영역이 앞에 붙는다. `--snapshot`·`--metrics-detail`·`--quit`과 함께 쓸 수 있다. 주지 않으면 파일로 쓰지 않고 디버그 출력(DebugView)으로만 남긴다. 토큰·이메일은 넣지 않는다.

## 읽는 것·저장하는 것

- 설정: `%APPDATA%\Mactatus\settings.json`(바꾸면 바로 저장)
- Claude CLI로 다시 읽을 때 쓰는 빈 작업 폴더: `%LOCALAPPDATA%\Mactatus\ClaudeProbe`
- **읽기만** 하는 파일: `%USERPROFILE%\.claude\.credentials.json`, `%USERPROFILE%\.codex\auth.json`(`CODEX_HOME`이 있으면 그 폴더), `%USERPROFILE%\.gemini\oauth_creds.json`, `%USERPROFILE%\.gemini\antigravity\daemon\*.json`
- 토큰은 메모리에서만 쓰고 `api.anthropic.com`, `chatgpt.com`, `cloudcode-pa.googleapis.com`, `oauth2.googleapis.com`과 이 PC의 Antigravity(`127.0.0.1`)에만 보낸다. 텔레메트리 없음
- 시작 프로그램: 설정 → 일반에서 켜면 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`에 등록한다. Windows 설정에서 꺼 둔 경우에는 안내만 하고 직접 바꾸지 않는다

## 폴더

```
windows/
├─ Mactatus.Windows.slnx       솔루션(Visual Studio 2026·dotnet CLI)
├─ build.cmd · run.cmd · test.cmd
├─ ci/check.ps1                빌드한 앱을 Windows 화면에서 실행해 보고 기록(GitHub Actions가 부름)
├─ src/Mactatus.Core/          Windows API 없는 부분(리눅스에서도 빌드·테스트)
│  ├─ Usage/                   Claude · Codex · Gemini(→ Antigravity) 조회·파서·알림 계획 (macOS UsageKit을 옮김)
│  ├─ Metrics/                 CPU·GPU 계산, 프로세스 표 해석, 표시 형식
│  ├─ Layout/                  알림 영역 창 위치 계산
│  └─ Settings/                설정(JSON)
├─ src/Mactatus.App/           WPF 앱(Fluent 테마)
│  ├─ Tray/                    알림 영역 아이콘(Shell_NotifyIcon)·숨은 메시지 창·아이콘 그림
│  ├─ Metrics/                 성능 카운터(PDH)·배터리·측정 반복
│  ├─ UI/                      알림 영역 창·사용량·시스템·설정 화면
│  ├─ Services/                시작 프로그램, 프로그램 아이콘, 스냅숏 모드
│  └─ Interop/Native.cs        Win32 선언
└─ tests/Mactatus.Core.Tests/  테스트(자체 실행기, 패키지 없음)
```

## 개발 규칙(macOS판 규칙에 더해)

- WPF 기본 Fluent 테마(`ThemeMode="System"`)의 리소스 키로만 색을 쓴다. 예외는 상태 색상 3개
- `.cmd` 파일은 ASCII만 쓴다(한국어 코드 페이지의 cmd.exe가 UTF-8을 잘못 읽는다). 줄 끝은 CRLF(`.gitattributes`)
- `.csproj`·`.props`의 XML 주석에 `--`를 쓰지 않는다(MSBuild가 실패한다)
- 비공식 경로(사용량 API, `NtQuerySystemInformation`의 문서에 없는 자리)는 파일 맨 위에 "비공식"과 확인한 버전을 적는다

## GitHub Actions에서 실제 Windows로 확인

`windows/`가 바뀐 커밋을 올리면 `.github/workflows/windows.yml`이 GitHub의 Windows 가상 머신(`windows-latest`)에서 돈다(공개 저장소라 무료). 순서:

1. `build.cmd`, `test.cmd`
2. `ci/check.ps1`: 스냅숏 → 알림 영역 모드(두 번째 실행으로 사용량 창 열기, 화면 가운데 클릭으로 닫히는지, 아이콘 클릭, Esc, 오른쪽 클릭 메뉴; 단계마다 화면 캡처와 앱의 보이는 창 목록) → 60초씩 CPU·메모리(창 닫힘, 시스템 창 열림, 창을 닫고 무거운 카운터가 닫힌 뒤, `--metrics-detail`; 작업 관리자의 메모리 값도) → 화면 읽기 프로그램이 두 창에서 읽는 이름(UI 자동화) → 강제 없이 끄기(`taskkill`, 안 꺼지면 남은 창을 기록하고 `--quit`) → 고대비를 켜고 스냅숏 → 실행마다 앱이 남긴 기록(`--log`. 예외가 있거나, 시스템 창을 열었는데 자세히 재지 않았으면 실패) → 이벤트 로그에 남은 앱 오류
3. 결과 폴더를 작업 결과물 `mactatus-windows`(실행 화면의 Artifacts)로 올리고, 같은 내용의 zip을 git blob(브랜치에 붙지 않는 파일)으로도 올린다. blob 번호와 `report.txt`·테스트 결과 요약은 실행의 알림(notice)에 나온다. 작업 결과물을 내려받을 수 없는 클라우드 세션은 `gh api repos/<소유자>/<저장소>/check-runs/<번호>/annotations`로 요약을, `gh api repos/<소유자>/<저장소>/git/blobs/<blob 번호>`로 zip(base64)을 읽는다

아이콘은 사람처럼 진짜 마우스로 누른다. Windows 11은 새 아이콘을 숨은 아이콘(작업 표시줄의 ^) 안에 두므로, 그때는 ^를 눌러 연 뒤 그 안의 아이콘을 누른다(이미 열려 있으면 바로 누른다). 그래도 안 되면 셸이 보내는 것과 같은 메시지(`WM_APP + 2`)를 보낸다. 가상 머신은 Windows 11이 아니라 Windows Server라서 글꼴·아크릴·GPU 값 등이 PC와 다를 수 있다. `report.txt` 맨 위의 환경 줄(OS·화면 크기·글꼴·그래픽 장치)을 보고 가려 본다. Windows PC에서도 `build.cmd` 뒤에 `pwsh windows\ci\check.ps1`로 같은 확인을 할 수 있다(앱이 꺼져 있을 때, 고대비를 잠깐 켰다 끈다).

## 리눅스(클라우드 세션)에서 확인하는 방법

Windows가 없을 때는 빌드·테스트와 Wine 확인까지만 할 수 있다. Wine은 Windows와 다르므로(아크릴·둥근 모서리·알림 영역·성능 카운터 없음) "죽지 않고 그려지는지"만 본다.

```bash
cd windows && dotnet build Mactatus.Windows.slnx && dotnet run --project tests/Mactatus.Core.Tests
```

Wine 확인 순서(2026-12-17, Ubuntu 24.04 · Wine 9.0):

1. `apt-get install --no-install-recommends wine wine64` 후 `mkdir -p /run/user/0 && chmod 700 /run/user/0`(없으면 Wine 9.0이 `free(): invalid pointer`로 죽는다)
2. `dotnet publish src/Mactatus.App/Mactatus.App.csproj -c Release -r win-x64 --self-contained -o <폴더>`
3. `WINEDLLOVERRIDES="mshtml="`로 접두사를 만든다(`mscoree`는 끄면 안 된다: .NET 파일을 못 읽는다)
4. Wine에는 Windows 글꼴이 없어 WPF가 "Unrecoverable system error"로 멈춘다. 리눅스 글꼴 사본의 이름을 Arial·Segoe UI·Malgun Gothic으로 바꿔 `drive_c/windows/Fonts`에 넣고 `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Fonts`에 등록한다
5. `xvfb-run -a -s "-screen 0 1920x1080x24" wine64 Mactatus.exe --snapshot <폴더>`

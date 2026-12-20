# Mactatus

[EN](#en) · [KR](#kr) · [Releases](https://github.com/Neon3579/Mactatus/releases)

## EN

Mactatus shows system activity and AI usage limits at a glance. This repository contains the macOS app and its Windows port. The Windows build has a Korean interface.

### Windows 11 x64

1. Download the **Windows x64 ZIP** from [Releases](https://github.com/Neon3579/Mactatus/releases). Extract the entire archive to a permanent folder and open `Mactatus.exe`.
2. Press **Ctrl+Alt+I** to open the island. Click outside to collapse it. Right-click a tray icon and choose **설정** to customize the summary, tabs and theme.
3. Open the notification tab and allow access when prompted. You can hide message previews while keeping the app name visible.

### Optional local registration

For real-time Windows notification events, run `register-identity.cmd` beside the EXE. Keep `register-identity.ps1` and `app\identity` in place. The app runs without registration.

- With Developer Mode enabled, the script registers the manifest directly.
- Otherwise, the Windows SDK tools MakeAppx and SignTool are required. The script signs a sparse package locally. Adding the certificate to the computer’s Trusted People store may require administrator rights. The EXE is unsigned.
- Before moving or deleting the folder, run `register-identity.cmd -Uninstall` from Command Prompt in that folder. Use administrator rights to remove machine-wide certificate trust. Add `-NoRestart` to skip restarting Mactatus.

For build instructions, see the [Windows guide](https://github.com/Neon3579/Mactatus/blob/v0.2.0/windows/README.md#en). To build the macOS app from source, run `scripts/build.sh release` on macOS.

## KR

Mactatus는 시스템 상태와 AI 사용 한도를 한눈에 보여 줍니다. 이 저장소에는 macOS 앱과 Windows 버전이 함께 있습니다. Windows 앱의 화면 언어는 한국어입니다.

### Windows 11 x64 시작하기

1. [릴리즈](https://github.com/Neon3579/Mactatus/releases)에서 **Windows x64 ZIP**을 받으세요. 계속 사용할 폴더에 전체 압축을 풀고 `Mactatus.exe`를 실행하세요.
2. **Ctrl+Alt+I**로 아일랜드를 열고 바깥을 클릭해 접으세요. 알림 영역 아이콘을 우클릭한 뒤 **설정**에서 요약 항목과 탭, 테마를 바꿀 수 있습니다.
3. 알림 탭을 열고 Windows가 요청하면 알림 접근을 허용하세요. 미리보기를 끄면 메시지 내용은 가리고 앱 이름만 표시합니다.

### 로컬 인증 및 패키지 등록 (선택)

Windows 알림 이벤트를 실시간으로 받으려면 EXE 옆의 `register-identity.cmd`를 실행하세요. `register-identity.ps1`과 `app\identity` 폴더는 그대로 두세요. 등록 없이도 앱을 사용할 수 있습니다.

- 개발자 모드에서는 매니페스트를 직접 등록합니다.
- 개발자 모드가 꺼져 있으면 Windows SDK의 MakeAppx와 SignTool이 필요합니다. 스크립트는 로컬에서 외부 위치 패키지에 서명합니다. 컴퓨터의 신뢰할 수 있는 사용자 저장소에 인증서를 추가할 때 관리자 권한이 필요할 수 있습니다. EXE는 서명되지 않았습니다.
- 폴더를 옮기거나 지우기 전에 해당 폴더의 명령 프롬프트에서 `register-identity.cmd -Uninstall`을 실행하세요. 컴퓨터에 등록된 인증서까지 제거하려면 관리자 권한으로 실행하세요. `-NoRestart`를 추가하면 앱 재시작을 건너뜁니다.

빌드 방법과 기능 설명은 [Windows 가이드](https://github.com/Neon3579/Mactatus/blob/v0.2.0/windows/README.md#kr)에서 확인하세요. macOS 앱은 macOS에서 `scripts/build.sh release`로 빌드합니다.

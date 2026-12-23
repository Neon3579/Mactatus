# Mactatus

[![자동 검사](https://github.com/Neon3579/Mactatus/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/Neon3579/Mactatus/actions/workflows/check.yml)

[EN](#en) · [KR](#kr) · [Releases](https://github.com/Neon3579/Mactatus/releases)

<p align="center">
  <img src="docs/images/windows-island.png" width="600" alt="Windows: 다이나믹 아일랜드의 시스템 탭(CPU, 메모리, GPU, 네트워크, 디스크)">
</p>

## EN

Mactatus keeps AI usage limits (Claude Code, Codex, Gemini or Antigravity) and system activity in view, and adds music controls, downloads, screenshots, clipboard history, a file tray and Bluetooth devices. On macOS it lives in the menu bar and the notch. On Windows everything sits in one island at the top of the screen. Both apps are available in English, Korean, Japanese and Simplified Chinese. They follow your system language, and you can choose another one in settings.

### macOS 26 or later

There is no prebuilt macOS app. Install Xcode 26 or later, then build and open it from source:

```bash
git clone https://github.com/Neon3579/Mactatus.git
```

```bash
cd Mactatus && scripts/run.sh
```

- Two menu bar icons: **AI usage** shows the limit closest to running out and **system** shows a CPU graph. Click them for every limit, or for memory, GPU, disk, network and battery.
- The **drawer (⌄)** lists the menu bar icons of other apps, including icons you turned off in System Settings → Menu Bar, and opens them. It needs the Accessibility permission.
- The **notch** holds music, Bluetooth, downloads, the file tray, screenshots and clipboard history (⌘⇧V). It appears only on the built-in display of a Mac with a notch.
- Without an Apple Development certificate the build is signed ad hoc, and macOS asks for the Accessibility permission again after every build.

### Windows 11 x64

1. Download the **Windows x64 ZIP** from [Releases](https://github.com/Neon3579/Mactatus/releases). Extract the entire archive to a permanent folder and open `Mactatus.exe`.
2. Press **Ctrl+Alt+I** to open the island. Click outside to collapse it. Right-click a tray icon and choose **Settings** to customize the summary, tabs and theme. Versions up to v0.2.2 are in Korean only.
3. Open the notification tab and allow access when prompted. You can hide message previews while keeping the app name visible.

The EXE is unsigned. For build instructions, all features and the optional registration for real-time notification events (`register-identity.cmd`), see the [Windows guide](windows/README.md#en).

### Privacy

- Sign-in tokens for the AI services are read from the files and keychain entries their own tools created. They stay in memory and go only to the official servers of each service.
- Clipboard history stays on your computer. Items that password managers mark as private are not saved.
- No telemetry. The usage endpoints are unofficial and can stop working at any time.

### License

[MIT with a non-commercial condition](LICENSE). You may use, change and share Mactatus for free as long as it is not for commercial purposes. Selling it or using it in a paid product or service requires permission. Parts made by others keep their own licenses, listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## KR

Mactatus는 AI 사용 한도(Claude Code·Codex·Gemini 또는 Antigravity)와 시스템 상태를 한눈에 보여 주고, 음악·다운로드·스크린샷·클립보드 기록·파일 트레이·블루투스 기기를 가까이 둡니다. macOS에서는 메뉴바와 노치에, Windows에서는 화면 위쪽의 다이나믹 아일랜드 하나에 모여 있습니다. 두 앱 모두 한국어·영어·일본어·중국어(간체)로 볼 수 있습니다. 컴퓨터의 언어를 따르고, 설정에서 다른 언어를 고를 수도 있습니다.

### macOS 26 이상

macOS용 실행 파일은 따로 올리지 않습니다. Xcode 26 이상을 설치한 뒤 소스에서 빌드하세요.

```bash
git clone https://github.com/Neon3579/Mactatus.git
```

```bash
cd Mactatus && scripts/run.sh
```

- **메뉴바 아이콘 두 개**: AI 사용량은 가장 빠듯한 한도를, 시스템은 CPU 그래프를 보여 줍니다. 누르면 모든 한도나 메모리·GPU·디스크·네트워크·배터리까지 볼 수 있습니다.
- **서랍(⌄)**: 다른 앱의 메뉴바 아이콘을 모아 보여 주고, 시스템 설정 → 메뉴 막대에서 꺼 둔 아이콘도 눌러 열 수 있습니다. 손쉬운 사용 권한이 필요합니다.
- **노치**: 음악·블루투스·다운로드·파일 트레이·스크린샷·클립보드 기록(⌘⇧V). 노치가 있는 맥의 내장 화면에서만 보입니다.
- Apple Development 인증서가 없으면 임시 서명으로 만들어지고, 빌드할 때마다 손쉬운 사용 권한을 다시 켜야 합니다.

### Windows 11 x64

1. [릴리즈](https://github.com/Neon3579/Mactatus/releases)에서 **Windows x64 ZIP**을 받으세요. 계속 사용할 폴더에 전체 압축을 풀고 `Mactatus.exe`를 실행하세요.
2. **Ctrl+Alt+I**로 아일랜드를 열고 바깥을 클릭해 접으세요. 알림 영역 아이콘을 우클릭한 뒤 **설정**에서 요약 항목과 탭, 테마를 바꿀 수 있습니다.
3. 알림 탭을 열고 Windows가 요청하면 알림 접근을 허용하세요. 미리보기를 끄면 메시지 내용은 가리고 앱 이름만 표시합니다.

EXE는 서명되지 않았습니다. 빌드 방법과 전체 기능, 알림을 실시간으로 받기 위한 등록(선택, `register-identity.cmd`)은 [Windows 가이드](windows/README.md#kr)에 있습니다.

### 개인정보

- AI 서비스의 로그인 토큰은 각 서비스의 도구가 만들어 둔 파일과 키체인에서 읽습니다. 메모리에서만 쓰고 해당 서비스의 공식 서버로만 보냅니다.
- 클립보드 기록은 그 컴퓨터에만 저장합니다. 비밀번호 관리자가 비공개로 표시한 항목은 저장하지 않습니다.
- 사용 정보를 수집하거나 보내지 않습니다. 사용량 조회는 비공식 경로라 언제든 막힐 수 있습니다.

### 라이선스

[MIT에 비상업 조건을 붙인 라이선스](LICENSE)입니다. 상업적인 목적이 아니면 자유롭게 쓰고, 고치고, 나눌 수 있습니다. 팔거나 유료 제품·서비스에 쓰려면 허락이 필요합니다. 다른 사람이 만든 부분은 각자의 라이선스를 따르며 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)에 적었습니다.

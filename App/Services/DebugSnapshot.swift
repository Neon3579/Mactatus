import AppKit
import CoreKit
import MetricsKit
import Modules
import NotchKit
import SwiftUI
import UsageKit

/// 개발 확인용: `Mactatus --snapshot <폴더>`로 실행하면 한 번 조회한 뒤
/// 화면을 라이트·다크 PNG로 그려 저장하고 종료한다(메뉴바를 열지 않고 화면을 확인할 때).
/// 다른 언어로 그리려면 뒤에 `-AppleLanguages "(ja)"`처럼 붙인다.
@MainActor
enum DebugSnapshot {
    static var outputDirectory: String? {
        let args = CommandLine.arguments
        guard let index = args.firstIndex(of: "--snapshot"), index + 1 < args.count else { return nil }
        return args[index + 1]
    }

    static func write(_ view: some View, to directory: String, name: String, width: CGFloat = 340) {
        for (suffix, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
            let host = NSHostingView(rootView: view
                .frame(width: width)
                .background(Color(nsColor: .windowBackgroundColor)))
            host.appearance = NSAppearance(named: appearance)
            host.frame.size = host.fittingSize
            let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            window.appearance = NSAppearance(named: appearance)
            window.contentView = host
            host.layoutSubtreeIfNeeded()
            guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { continue }
            host.cacheDisplay(in: host.bounds, to: rep)
            let url = URL(fileURLWithPath: directory).appendingPathComponent("\(name)-\(suffix).png")
            try? rep.representation(using: .png, properties: [:])?.write(to: url)
        }
    }

    static func writeAll(to directory: String, settings: AppSettings, usage: UsageStore, metrics: MetricsStore,
                         settingsView: SettingsView, onboarding: OnboardingWindow) async {
        metrics.detailVisible = true
        metrics.start()
        await usage.refresh()
        try? await Task.sleep(for: .seconds(3))
        write(UsagePopover(store: usage), to: directory, name: "usage-popover")
        let sample = UsageStore(providers: ProviderID.allCases.map(SampleUsage.init), isEnabled: { _ in true }, interval: { 180 })
        await sample.refresh()
        write(UsagePopover(store: sample), to: directory, name: "usage-popover-sample")
        write(SystemPopover(store: metrics, settings: settings), to: directory, name: "system-popover")
        // 배터리·온도 센서가 없는 맥에서도 그 카드가 나오게 예시 값으로 한 번 더
        let macBook = MetricsStore()
        macBook.showPreview()
        write(SystemPopover(store: macBook, settings: settings), to: directory, name: "system-popover-sample")
        write(HStack(spacing: 16) {
            ForEach(SystemLabelStyle.allCases, id: \.self) { style in
                SystemMenuLabelPreview(store: metrics, style: style)
            }
            UsageMenuLabel(store: usage)
        }.padding(8), to: directory, name: "menu-labels", width: 340)
        write(DrawerSnapshotPreview(trusted: true), to: directory, name: "drawer", width: 320)
        write(DrawerSnapshotPreview(trusted: false), to: directory, name: "drawer-permission", width: 320)
        writeNotch(to: directory)
        let clipboard = ClipboardModule()
        write(ClipboardPopup.preview(clipboard), to: directory, name: "clipboard-popup-empty", width: ClipboardPopup.width)
        clipboard.showPreview(clipboardSample)
        write(ClipboardPopup.preview(clipboard), to: directory, name: "clipboard-popup", width: ClipboardPopup.width)
        write(settingsView, to: directory, name: "settings", width: 660)
        // 설정 창의 오른쪽(왼쪽 목록 180을 뺀 폭). 스크롤해야 보이는 것까지 나오게 높이를 늘린다
        for pane in SettingsView.Pane.allCases {
            write(settingsView.detail(pane).frame(height: pane == .notch ? 920 : 680), to: directory,
                  name: "settings-\(pane.rawValue)", width: 480)
        }
        write(onboarding.preview, to: directory, name: "onboarding", width: 520)
    }

    /// 예시 파일(어느 맥에나 있는 시스템 앱)
    private static let files = ["Notes", "Preview", "Safari"].map { URL(fileURLWithPath: "/System/Applications/\($0).app") }

    private static var clipboardSample: [ClipboardItem] {
        [ClipboardItem(content: .text(String(localized: "회의는 내일 오후 3시")), isPinned: true),
         ClipboardItem(content: .text("https://example.com/report")),
         ClipboardItem(content: .files(files.map(\.path)))]
    }

    // MARK: - 노치

    private static func writeNotch(to directory: String) {
        func write(_ name: String, expanded: Bool, _ modules: NotchModule...) {
            let notch = NotchController()
            notch.modules = modules
            Self.write(notch.previewView(expanded: expanded), to: directory, name: name, width: 680)
        }
        func module<Module: NotchModule>(_ module: Module, _ prepare: (Module) -> Void) -> Module {
            prepare(module)
            return module
        }

        let song = NowPlaying(bundleID: "com.apple.Music", title: "Snapshot Song", artist: "Mactatus", album: "Preview",
                              isPlaying: true, duration: 214, elapsed: 75, timestamp: .now, playbackRate: 1)
        write("notch-compact", expanded: false, module(MediaModule(paths: nil)) { $0.showPreview(song) })
        write("notch-expanded", expanded: true, module(MediaModule(paths: nil)) { $0.showPreview(song) })
        write("notch-empty", expanded: true, module(MediaModule(paths: nil)) { $0.showPreview(nil) })
        write("notch-media-missing", expanded: true, MediaModule(paths: nil))

        // 잠깐 뜨는 알림
        let airpods = BluetoothDeviceInfo(id: "preview", name: "AirPods Pro", symbol: "airpodspro",
                                          battery: BatteryLevels(left: 85, right: 80, caseLevel: 60))
        let named = BluetoothDeviceInfo(id: "long", name: String(localized: "홍길동의 AirPods Pro"), symbol: "airpodspro", battery: BatteryLevels())
        write("notch-bluetooth", expanded: false, module(BluetoothModule()) { $0.showPreview(airpods, isConnected: true) })
        write("notch-bluetooth-long", expanded: false, module(BluetoothModule()) { $0.showPreview(named, isConnected: true) })
        write("notch-bluetooth-lost", expanded: false, module(BluetoothModule()) { $0.showPreview(named, isConnected: false) })
        let known = DownloadItem(id: "a", name: "Xcode.xip", fraction: 0.42, secondsRemaining: 150)
        let unknown = DownloadItem(id: "b", name: "Mactatus.zip", fraction: nil, secondsRemaining: nil)
        let app = URL(fileURLWithPath: "/System/Applications/Notes.app")
        write("notch-download", expanded: false, module(DownloadsModule()) { $0.showPreview(active: [known], recent: [], finished: nil) })
        write("notch-download-unknown", expanded: false, module(DownloadsModule()) { $0.showPreview(active: [unknown], recent: [], finished: nil) })
        write("notch-download-done", expanded: false, module(DownloadsModule()) { $0.showPreview(active: [], recent: [app], finished: app) })
        let statuses: [(String, StatusModule.StatusEvent)] = [
            ("notch-charging", .charging(percent: 80)), ("notch-charging-unknown", .charging(percent: nil)),
            ("notch-low-power", .lowPower(true)), ("notch-caps-lock", .capsLock(false)),
        ]
        for (name, event) in statuses {
            write(name, expanded: false, module(StatusModule()) { $0.showPreview(event) })
        }
        write("notch-tray-added", expanded: false, module(FileTrayModule()) { $0.showPreview([app], flashCount: 12) })
        write("notch-screenshot-new", expanded: false, module(ScreenshotModule()) { $0.showPreview([app], flashing: app) })

        // 펼친 화면
        write("notch-tray", expanded: true, module(FileTrayModule()) { $0.showPreview(files, flashCount: nil) })
        write("notch-tray-empty", expanded: true, FileTrayModule())
        write("notch-screenshot", expanded: true, module(ScreenshotModule()) { $0.showPreview(files, flashing: nil) })
        write("notch-screenshot-empty", expanded: true, ScreenshotModule())
        write("notch-clipboard", expanded: true, module(ClipboardModule()) { $0.showPreview(clipboardSample) })
        write("notch-clipboard-empty", expanded: true, ClipboardModule())
        write("notch-download-expanded", expanded: true, module(DownloadsModule()) { $0.showPreview(active: [known, unknown], recent: [app], finished: nil) })
        write("notch-download-empty", expanded: true, DownloadsModule())
        write("notch-bluetooth-expanded", expanded: true, module(BluetoothModule()) { $0.showPreview(airpods, isConnected: true) })
        write("notch-bluetooth-empty", expanded: true, BluetoothModule())
    }
}

/// 실제 사용량 대신 보여줄 예시: 한도 이름, 리셋 시각, 설명, 오류가 한 번씩 나온다.
private struct SampleUsage: UsageProvider {
    let id: ProviderID

    func fetch() async throws -> UsageSnapshot {
        switch id {
        case .claude:
            snapshot(plan: "Max", [window(hours: 5, used: 42, resetsIn: 11_550), window(hours: 168, used: 76, resetsIn: 187_300)],
                     notes: [String(localized: "오늘: 응답 \(128)개 · 입력 \("1.2M") · 출력 \("84K") 토큰")])
        case .codex:
            snapshot(plan: "Plus", [window(hours: 720, used: 93, resetsIn: 30)], notes: [String(localized: "한도 즉시 리셋 쿠폰 \(1)개 사용 가능")])
        case .gemini:
            throw UsageIssue.needsAction("Antigravity 앱을 켜면 Gemini 한도를 볼 수 있어요.")
        }
    }

    private func snapshot(plan: String, _ windows: [UsageWindow], notes: [String]) -> UsageSnapshot {
        UsageSnapshot(provider: id, source: id.displayName, plan: plan, windows: windows, notes: notes)
    }

    private func window(hours: Double, used: Double, resetsIn seconds: TimeInterval) -> UsageWindow {
        UsageWindow(id: "\(hours)", title: UsageFormat.windowTitle(seconds: hours * 3600), usedPercent: used, resetsAt: .now + seconds)
    }
}

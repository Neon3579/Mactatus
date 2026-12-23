import AppKit
import Observation

/// 화면 언어. 처음에는 맥의 언어를 따르고, 설정에서 고르면 이 앱만 그 언어로 바뀐다.
///
/// 이 앱의 `AppleLanguages`에 저장하므로 시스템 설정 → 일반 → 언어 및 지역의 앱별 언어와 같은 값이다.
/// macOS는 앱이 켜질 때만 이 값을 읽어서, 바꾼 뒤에는 앱을 다시 시작해야 한다.
@MainActor
@Observable
final class AppLanguage {
    /// 번역이 있는 언어(Support/Localizable.xcstrings)와 그 언어로 적은 이름
    static let choices: [(code: String, name: String)] = [("ko", "한국어"), ("en", "English"), ("ja", "日本語"), ("zh-Hans", "简体中文")] // 번역 안 함
    private static let key = "AppleLanguages"

    /// 고른 언어. 비어 있으면 맥의 언어를 따른다
    var selection: String {
        didSet {
            if selection.isEmpty {
                UserDefaults.standard.removeObject(forKey: Self.key)
            } else {
                UserDefaults.standard.set([selection], forKey: Self.key)
            }
        }
    }

    init() {
        selection = Bundle.main.bundleIdentifier.flatMap(Self.stored).flatMap(Self.best) ?? ""
    }

    /// 지금 보이는 언어와 고른 언어가 달라서 다시 시작해야 하는지
    var needsRestart: Bool {
        let languages = selection.isEmpty ? Self.stored(in: UserDefaults.globalDomain) ?? [] : [selection]
        return Self.best(languages) != Bundle.main.preferredLocalizations.first
    }

    /// 앱을 껐다가 다시 켠다. 이 앱이 끝나기를 기다렸다가 여는 일은 잠깐 띄운 셸이 맡는다.
    /// 방금 꺼진 앱을 열라는 요청은 macOS가 흘려버릴 때가 있어서(macOS 27.0.1), 켜질 때까지 다시 연다.
    func restart() {
        let script = """
            while kill -0 "$1" 2>/dev/null; do sleep 0.1; done
            for try in 1 2 3 4 5 6 7 8 9 10; do
              open "$2"; sleep 1
              pgrep -qx "$3" && exit
            done
            """
        let shell = Process()
        shell.executableURL = URL(fileURLWithPath: "/bin/sh")
        shell.arguments = ["-c", script, "sh", String(ProcessInfo.processInfo.processIdentifier),
                           Bundle.main.bundlePath, ProcessInfo.processInfo.processName]
        do { try shell.run() } catch { return }
        NSApp.terminate(nil)
    }

    /// 한 앱(또는 맥 전체)에 저장된 값만 읽는다. `UserDefaults.standard.stringArray`는 둘을 섞어서 돌려준다.
    private static func stored(in domain: String) -> [String]? {
        UserDefaults.standard.persistentDomain(forName: domain)?[key] as? [String]
    }

    /// 번역이 있는 언어 가운데 macOS가 고를 언어
    private static func best(_ languages: [String]) -> String? {
        Bundle.preferredLocalizations(from: choices.map(\.code), forPreferences: languages).first
    }
}

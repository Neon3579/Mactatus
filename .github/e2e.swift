// 임시: 맥의 언어를 바꿔 가며 앱을 켜 보고, 설정 창에서 언어를 골라 다시 시작해 본다(확인이 끝나면 지운다)
import AppKit
import ApplicationServices

setvbuf(stdout, nil, _IONBF, 0)
let folder = CommandLine.arguments[1]
let appPath = CommandLine.arguments[2]
let bundleID = "app.mactatus.Mactatus"
var failures: [String] = []
func check(_ ok: Bool, _ what: String) {
    print(ok ? "  ✓" : "  ✕", what)
    if !ok { failures.append(what) }
}

// MARK: - 기다리기·실행하기

func pause(_ seconds: Double) {
    let end = Date(timeIntervalSinceNow: seconds)
    repeat {
        _ = RunLoop.current.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
        usleep(20_000)
    } while Date() < end
}
@discardableResult
func shell(_ path: String, _ arguments: [String]) -> String {
    let process = Process()
    let pipe = Pipe()
    process.executableURL = URL(fileURLWithPath: path)
    process.arguments = arguments
    process.standardOutput = pipe
    process.standardError = pipe
    do { try process.run() } catch { return "실행 못 함: \(error)" }
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    return String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
}
func waitFor<T>(_ what: String, _ seconds: Double = 12, _ body: () -> T?) -> T? {
    let end = Date(timeIntervalSinceNow: seconds)
    repeat {
        if let value = body() { return value }
        pause(0.15)
    } while Date() < end
    print("  못 찾음: \(what)")
    if let app = current() { roots(app).forEach { dump($0) } }
    shell("/usr/sbin/screencapture", ["-x", "\(folder)/failed-\(failures.count).png"])
    failures.append(what)
    return nil
}

// MARK: - 앱과 손쉬운 사용

func running() -> NSRunningApplication? {
    pause(0.03)
    return NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first { !$0.isTerminated && kill($0.processIdentifier, 0) == 0 }
}
func current() -> AXUIElement? {
    guard let pid = running()?.processIdentifier else { return nil }
    let element = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(element, 2)
    return element
}
func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
}
func element(_ parent: AXUIElement, _ name: String) -> AXUIElement? {
    guard let value = attribute(parent, name), CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
    return (value as! AXUIElement)
}
func string(_ element: AXUIElement, _ name: String) -> String { attribute(element, name) as? String ?? "" }
func children(_ element: AXUIElement) -> [AXUIElement] { attribute(element, "AXChildren") as? [AXUIElement] ?? [] }
func label(_ element: AXUIElement) -> String {
    ["AXTitle", "AXDescription", "AXValue", "AXHelp"].map { string(element, $0) }.filter { !$0.isEmpty }.joined(separator: " | ")
}
func roots(_ app: AXUIElement) -> [AXUIElement] {
    (attribute(app, "AXWindows") as? [AXUIElement] ?? [])
        + ["AXFocusedWindow", "AXMainWindow", "AXExtrasMenuBar"].compactMap { element(app, $0) } + children(app)
}
func dump(_ element: AXUIElement, _ depth: Int = 2) {
    print(String(repeating: "  ", count: depth) + string(element, "AXRole"), label(element))
    if depth < 16 { children(element).forEach { dump($0, depth + 1) } }
}
func find(_ element: AXUIElement, _ role: String, _ text: String, _ depth: Int = 0) -> AXUIElement? {
    if string(element, "AXRole") == role, text.isEmpty || label(element).contains(text) { return element }
    guard depth < 18 else { return nil }
    for child in children(element) { if let found = find(child, role, text, depth + 1) { return found } }
    return nil
}
func search(_ role: String, _ text: String) -> AXUIElement? {
    guard let app = current() else { return nil }
    for root in roots(app) { if let found = find(root, role, text) { return found } }
    return nil
}
func press(_ element: AXUIElement?) {
    guard let element else { return }
    let name = label(element)
    let result = AXUIElementPerformAction(element, "AXPress" as CFString)
    print("  누름: \(name)", result == .success ? "" : "(\(result.rawValue))")
}
func statusItems() -> [String] {
    guard let app = current(), let bar = element(app, "AXExtrasMenuBar") else { return [] }
    return children(bar).map(label)
}

// MARK: - 앱에 나오는 글자

struct Words { let item, settings, window, restart, follow: String }
let words = [
    "ko": Words(item: "AI 사용량", settings: "설정…", window: "Mactatus 설정", restart: "지금 다시 시작", follow: "시스템 설정 따름"),
    "en": Words(item: "AI Usage", settings: "Settings…", window: "Mactatus Settings", restart: "Restart Now", follow: "Same as system"),
    "ja": Words(item: "AI使用量", settings: "設定…", window: "Mactatus", restart: "今すぐ再起動", follow: "システム設定に合わせる"),
    "zh": Words(item: "AI 用量", settings: "设置…", window: "Mactatus", restart: "立即重新启动", follow: "跟随系统设置"),
]

/// 켜져 있는 앱의 (번호, 부모, 켠 시각). 손쉬운 사용이나 앱 목록 대신 프로세스 목록을 본다
func processes() -> [String] {
    shell("/bin/ps", ["-axo", "pid=,ppid=,lstart=,command="]).split(separator: "\n").map(String.init)
        .filter { $0.hasSuffix("Contents/MacOS/Mactatus") }.map { $0.trimmingCharacters(in: .whitespaces) }
}
func stamp() -> String { let f = DateFormatter(); f.dateFormat = "HH:mm:ss.SSS"; return f.string(from: Date()) }
var logsShown = 0
/// 앱을 켜거나 끈 일을 적은 시스템 기록
func systemLog(_ seconds: Int) {
    guard logsShown < 3 else { return }
    logsShown += 1
    let predicate = "(eventMessage CONTAINS[c] 'mactatus') AND process IN {'launchd','launchservicesd','runningboardd','lsd','open','loginwindow','CoreServicesUIAgent','ControlCenter','MenuBarAgent','talagentd','Dock','WindowManager','SystemUIServer','tccd','ReportCrash','osanalyticshelper'}"
    let text = shell("/usr/bin/log", ["show", "--last", "\(seconds)s", "--style", "compact", "--info", "--predicate", predicate])
    let lines = text.split(separator: "\n").map(String.init)
    print("  --- 시스템 기록 \(lines.count)줄")
    lines.filter { line in ["launch", "Launch", "exit", "terminat", "Terminat", "quit", "Quit", "spawn", "open", "crash", "Crash", "respring", "relaunch"].contains { line.contains($0) } }
        .prefix(110).forEach { print("  |", $0.prefix(330)) }
}
@discardableResult
func launch() -> Bool {
    let old = processes()
    if !old.isEmpty { print("  켜기 전부터 켜져 있음:", old) }
    print("  open \(stamp()):", shell("/usr/bin/open", [appPath]))
    pause(0.3)
    print("  켜진 앱:", processes())
    return old.isEmpty
}
/// 끄고 나서 2초 동안 다시 켜지는지 지켜본다. 다시 켜졌으면 false
@discardableResult
func quit(_ why: String = "") -> Bool {
    guard let app = running() else { print("  끌 앱이 없음"); return true }
    let pid = app.processIdentifier
    print("  끄기 \(stamp()) \(pid) 보냄: \(app.terminate()) \(why)")
    let start = Date()
    while kill(pid, 0) == 0, Date().timeIntervalSince(start) < 8 { pause(0.03) }
    print("  \(kill(pid, 0) == 0 ? "8초가 지나도 안 꺼짐" : "꺼짐") \(stamp()) \(String(format: "%.2f", Date().timeIntervalSince(start)))초")
    pause(2)
    let again = processes()
    guard !again.isEmpty else { return true }
    print("  ! 끈 뒤에 켜져 있음:", again)
    systemLog(12)
    shell("/usr/bin/pkill", ["-9", "-x", "Mactatus"])
    pause(1)
    print("  강제로 끈 뒤:", processes())
    return false
}
func waitForItem(_ language: String) -> AXUIElement? {
    let name = words[language]!.item
    let item = waitFor("메뉴바의 \(name)") { () -> AXUIElement? in
        guard let app = current(), let bar = element(app, "AXExtrasMenuBar") else { return nil }
        return children(bar).first { label($0).contains(name) }
    }
    print("  메뉴바:", statusItems())
    return item
}
func openSettings(_ language: String, _ picture: String) -> Bool {
    press(waitForItem(language))
    guard let button = waitFor("팝오버의 \(words[language]!.settings)", 8, { search("AXButton", words[language]!.settings) }) else { return false }
    press(button)
    guard waitFor("언어 고르는 자리", 8, { search("AXPopUpButton", "") }) != nil else { return false }
    pause(0.8)
    shoot(picture)
    return true
}
func shoot(_ name: String) {
    var arguments = ["-x"]
    if let app = current(), let window = (attribute(app, "AXWindows") as? [AXUIElement] ?? []).first(where: { find($0, "AXPopUpButton", "") != nil }),
       let position = attribute(window, "AXPosition"), let size = attribute(window, "AXSize") {
        var point = CGPoint.zero, extent = CGSize.zero
        AXValueGetValue(position as! AXValue, .cgPoint, &point)
        AXValueGetValue(size as! AXValue, .cgSize, &extent)
        print("  창: \(string(window, "AXTitle")) \(point) \(extent)")
        arguments.append("-R\(Int(point.x) - 10),\(Int(point.y) - 10),\(Int(extent.width) + 20),\(Int(extent.height) + 20)")
    }
    let output = shell("/usr/sbin/screencapture", arguments + ["\(folder)/\(name).png"])
    if !output.isEmpty { print("  화면 찍기:", output) }
}
func setSystem(_ languages: [String]) { shell("/usr/bin/defaults", ["write", "-g", "AppleLanguages", "-array"] + languages) }
func stored() -> String { shell("/usr/bin/defaults", ["read", bundleID, "AppleLanguages"]) }

// MARK: - 시험

AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), 2)
print("손쉬운 사용:", AXIsProcessTrusted(), "화면:", NSScreen.main.map { "\($0.frame)" } ?? "-")
let before = shell("/usr/bin/defaults", ["read", "-g", "AppleLanguages"])
print("처음 언어:", before)

print("0. 꺼진 뒤 다시 켜지는지")
setSystem(["en-US"])
func trial(_ name: String, _ body: () -> Void) {
    print("== \(name)")
    launch()
    _ = waitForItem("en")
    body()
    check(quit(name), "\(name): 꺼진 채로 있음")
}
for number in 1...2 { trial("그냥 끄기 \(number)") { pause(1) } }
trial("팝오버만 열고 끄기") { press(waitForItem("en")); pause(1.5) }
for number in 1...4 { trial("설정 창을 열고 끄기 \(number)") { _ = openSettings("en", "quit-\(number)"); pause(0.5) } }

print("1. 맥의 언어를 따르는지")
for list in [["en-KR", "ko-KR"], ["ko-KR", "en-KR"], ["en-US", "ko-KR"]] {
    print("  계산 \(list) →", Bundle.preferredLocalizations(from: ["ko", "en", "ja", "zh-Hans"], forPreferences: list))
}
var pictured = Set<String>()
for (languages, expected) in [(["ko-KR"], "ko"), (["en-KR", "ko-KR"], "en"), (["ko-KR", "en-KR"], "ko"), (["en-KR", "ko-KR"], "en"), (["ja-JP", "en-US"], "ja"), (["zh-Hans-CN"], "zh"), (["zh-Hans-SG", "en-SG"], "zh"),
                              (["zh-Hant-TW", "en-US"], "en"), (["zh-Hant-HK"], "en"), (["fr-FR"], "en"), (["fr-FR", "ja-JP"], "ja")] {
    print("== \(languages)")
    setSystem(languages)
    print("  맥의 언어:", shell("/usr/bin/defaults", ["read", "-g", "AppleLanguages"]).split(whereSeparator: \.isWhitespace).joined(separator: " "))
    launch()
    let found = waitForItem(expected) != nil
    check(found, "\(languages) → \(expected)")
    if found, pictured.insert(expected).inserted || languages == ["fr-FR"] {
        if openSettings(expected, "settings-\(languages.joined(separator: "+"))") {
            check(search("AXButton", words[expected]!.restart) == nil, "언어를 바꾸지 않았으면 다시 시작 줄이 없음")
        }
    }
    quit()
}

print("2. 설정에서 언어를 고르고 다시 시작하기")
func change(from language: String, choose name: String, to next: String, _ picture: String) {
    guard let old = running()?.processIdentifier, openSettings(language, "\(picture)-1"), let popup = search("AXPopUpButton", "") else { return }
    print("  지금 고른 값:", label(popup))
    press(popup)
    let item = waitFor("\(name) 항목", 8) { () -> AXUIElement? in find(popup, "AXMenuItem", name) ?? search("AXMenuItem", name) }
    shoot("\(picture)-2-menu")
    press(item)
    guard let button = waitFor("다시 시작 단추", 8, { search("AXButton", words[language]!.restart) }) else { return }
    pause(0.5)
    shoot("\(picture)-3-restart")
    print("  저장된 값:", stored())
    press(button)
    let started = Date()
    let new = waitFor("다시 켜진 앱", 15) { () -> pid_t? in
        guard let pid = running()?.processIdentifier, pid != old else { return nil }
        return pid
    }
    print("  \(old) → \(new.map(String.init) ?? "-"), \(String(format: "%.1f", Date().timeIntervalSince(started)))초")
    check(waitForItem(next) != nil, "다시 켜지면 \(next)")
    check(NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).filter { !$0.isTerminated }.count == 1, "앱이 하나만 켜져 있음")
}
setSystem(["en-US"])
launch()
change(from: "en", choose: "日本語", to: "ja", "change-ja")
check(stored().contains("ja"), "일본어가 저장됨: \(stored())")
change(from: "ja", choose: words["ja"]!.follow, to: "en", "change-back")
check(!stored().contains("ja"), "저장된 언어가 지워짐: \(stored())")
quit()

print(failures.isEmpty ? "모두 통과" : "실패 \(failures.count)개: \(failures)")
exit(failures.isEmpty ? 0 : 1)

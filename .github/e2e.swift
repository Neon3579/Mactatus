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
/// 그 시각의 앞뒤로 앱을 켜거나 끈 일을 적은 시스템 기록
func systemLog(_ around: Date, before: Double = 0.5, after: Double = 3, lines limit: Int = 90) {
    let day = DateFormatter(), exact = DateFormatter()
    day.dateFormat = "yyyy-MM-dd HH:mm:ss"
    exact.dateFormat = "yyyy-MM-dd HH:mm:ss.SSS"
    let from = around.addingTimeInterval(-before), to = around.addingTimeInterval(after)
    let predicate = "process == 'open' OR (eventMessage CONTAINS[c] 'mactatus' AND process IN {'launchd','launchservicesd','runningboardd','CoreServicesUIAgent','MenuBarAgent','loginwindow','sh','Mactatus'})"
    let text = shell("/usr/bin/log", ["show", "--start", day.string(from: from), "--end", day.string(from: to.addingTimeInterval(1)), "--style", "compact", "--info", "--debug", "--predicate", predicate])
    let noise = ["ssertion", "nherit", "st_dev", "st_ino", "refs=1", "powerlog", "Setting ", "CopyAndUpdate", "UpdateInformation", "tcc", "TCC", "Cache Hit", "auditToken"]
    let lines = text.split(separator: "\n").map(String.init).filter { line in
        line.hasPrefix("20") && line.prefix(23) >= exact.string(from: from) && line.prefix(23) <= exact.string(from: to) && !noise.contains { line.contains($0) }
    }
    print("  --- 시스템 기록 \(exact.string(from: around).suffix(12)) 앞뒤 \(lines.count)줄")
    for line in lines.prefix(limit) { print("  |", line.dropFirst(11).prefix(300)) }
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
/// 끄고 나서 2초 뒤에 다시 켜져 있는지 본다. 켜져 있으면 false
@discardableResult
func quit() -> Bool {
    guard let app = running() else { print("  끌 앱이 없음"); return true }
    let pid = app.processIdentifier, start = Date()
    app.terminate()
    while kill(pid, 0) == 0, Date().timeIntervalSince(start) < 8 { pause(0.03) }
    pause(2)
    let again = processes()
    guard !again.isEmpty else { return true }
    print("  ! 끈 뒤에 켜져 있음: \(pid) → \(again)")
    if logsShown < 2 { logsShown += 1; systemLog(start) }
    shell("/usr/bin/pkill", ["-9", "-x", "Mactatus"])
    pause(1)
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
func openSettings(_ language: String, _ picture: String? = nil) -> Bool {
    press(waitForItem(language))
    guard let button = waitFor("팝오버의 \(words[language]!.settings)", 8, { search("AXButton", words[language]!.settings) }) else { return false }
    press(button)
    guard waitFor("언어 고르는 자리", 8, { search("AXPopUpButton", "") }) != nil else { return false }
    pause(0.5)
    if let picture { shoot(picture) }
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

setSystem(["en-US"])
func mode(_ key: String, _ value: String) { shell("/usr/bin/defaults", ["write", bundleID, key, value]) }

print("1. 설정 창을 연 채 끄기")
var relaunched = 0
for number in 1...8 {
    print("== 끄기 \(number)")
    launch()
    if openSettings("en"), !quit() { relaunched += 1 }
}
print("## 8번 가운데 \(relaunched)번 저절로 다시 켜짐")

print("2. 언어를 고르고 다시 시작하기")
let names = ["en": "English", "ko": "한국어", "ja": "日本語", "zh": "简体中文"]
let trace = "/tmp/restart.log"
var traced = 0
func traceLines() -> String {
    let text = (try? String(contentsOfFile: trace, encoding: .utf8)) ?? ""
    defer { traced = text.count }
    return String(text.dropFirst(traced)).trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "\n", with: "\n  : ")
}
/// 언어를 고르고 "지금 다시 시작"을 누른다. 그 언어로 하나만 켜져 있으면 true
func change(from language: String, to next: String) -> Bool {
    guard let old = running()?.processIdentifier, openSettings(language), let popup = search("AXPopUpButton", "") else { return false }
    press(popup)
    press(waitFor("\(names[next]!) 항목", 5) { () -> AXUIElement? in find(popup, "AXMenuItem", names[next]!) ?? search("AXMenuItem", names[next]!) })
    guard let button = waitFor("다시 시작 단추", 5, { search("AXButton", words[language]!.restart) }) else { return false }
    pause(0.3)
    let start = Date()
    press(button)
    while Date().timeIntervalSince(start) < 9, processes().allSatisfy({ $0.hasPrefix("\(old) ") }) { pause(0.05) }
    print("  \(String(format: "%.2f", Date().timeIntervalSince(start)))초: \(old) → \(processes())")
    pause(2)
    let alive = processes()
    print("  : \(traceLines())")
    guard alive.count == 1, !alive[0].hasPrefix("\(old) ") else {
        print("  ✕ 켜져 있는 앱 \(alive.count)개: \(alive)")
        systemLog(start, before: 0.3, after: 4)
        return false
    }
    return waitForItem(next) != nil
}
let order = ["ja", "ko", "zh", "en"]
for name in ["now", "retry", "now", "retry"] {
    mode("restart.mode", name)
    var good = 0, now = "en"
    shell("/usr/bin/defaults", ["write", bundleID, "AppleLanguages", "-array", "en"])
    launch()
    for next in order + order.prefix(2) {
        print("== \(name): \(now) → \(next)")
        if change(from: now, to: next) {
            good += 1
            now = next
        } else {
            shell("/usr/bin/pkill", ["-9", "-x", "Mactatus"])
            pause(1)
            shell("/usr/bin/defaults", ["write", bundleID, "AppleLanguages", "-array", next == "zh" ? "zh-Hans" : next])
            launch()
            now = next
        }
    }
    print("## \(name): 6번 가운데 \(good)번 됨")
    shell("/usr/bin/pkill", ["-9", "-x", "Mactatus"])
    pause(1)
}

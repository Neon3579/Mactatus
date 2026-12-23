// 임시: 앱을 여러 번 켰다 꺼 보며 저절로 다시 켜지는지 세고, 아이콘 자리가 그대로인지 본다(확인이 끝나면 지운다)
import AppKit
import ApplicationServices

setvbuf(stdout, nil, _IONBF, 0)
let folder = CommandLine.arguments[1]
let appPath = CommandLine.arguments[2]
/// 할 시험: "event:30,button:10,signal:5"(끄는 길마다 몇 번), "restart:8"(지금 다시 시작), "move:2,move-restart:2"(아이콘 자리).
/// "wsleep/event:5"처럼 앞에 붙이면 앱의 끄기 방법(quit.mode)을 바꿔서 한다
let plan: [(mode: String, times: Int)] = CommandLine.arguments[3].split(separator: ",").map {
    let parts = $0.split(separator: ":")
    return (String(parts[0]), Int(parts[1])!)
}
func action(_ mode: String) -> String { String(mode.split(separator: "/").last!) }
func times(_ name: String) -> Int { plan.first { $0.mode == name }?.times ?? 0 }
let bundleID = "app.mactatus.Mactatus"
let started = Date()

// MARK: - 기다리기·실행하기

func pause(_ seconds: Double) {
    let end = Date(timeIntervalSinceNow: seconds)
    repeat {
        _ = RunLoop.current.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
        usleep(10_000)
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
        pause(0.1)
    } while Date() < end
    print("  못 찾음: \(what)")
    return nil
}
let stampFormat: DateFormatter = {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.dateFormat = "yyyy-MM-dd HH:mm:ss.SSS"
    return formatter
}()
func stamp(_ date: Date = Date()) -> String { stampFormat.string(from: date) }

// MARK: - 앱과 손쉬운 사용

/// 켜져 있는 앱의 프로세스 번호(앱 목록 대신 프로세스 목록을 본다)
func pids() -> [pid_t] {
    var list = [pid_t](repeating: 0, count: 8192)
    let count = proc_listallpids(&list, Int32(list.count * MemoryLayout<pid_t>.stride))
    var found: [pid_t] = []
    var path = [CChar](repeating: 0, count: 4096)
    for pid in list.prefix(max(Int(count), 0)) where pid > 0 {
        if proc_pidpath(pid, &path, 4096) > 0, String(cString: path).hasSuffix("/Contents/MacOS/Mactatus") { found.append(pid) }
    }
    return found.sorted()
}
func running() -> NSRunningApplication? {
    pause(0.02)
    return NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first { !$0.isTerminated && kill($0.processIdentifier, 0) == 0 }
}
func application(_ pid: pid_t) -> AXUIElement {
    let element = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(element, 2)
    return element
}
func current() -> AXUIElement? { running().map { application($0.processIdentifier) } }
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
func frame(_ element: AXUIElement) -> CGRect {
    guard let position = attribute(element, "AXPosition"), let size = attribute(element, "AXSize") else { return .null }
    var point = CGPoint.zero, extent = CGSize.zero
    AXValueGetValue(position as! AXValue, .cgPoint, &point)
    AXValueGetValue(size as! AXValue, .cgSize, &extent)
    return CGRect(origin: point, size: extent)
}
func label(_ element: AXUIElement) -> String {
    ["AXTitle", "AXDescription", "AXValue", "AXHelp"].map { string(element, $0) }.filter { !$0.isEmpty }.joined(separator: " | ")
}
func find(_ element: AXUIElement, _ role: String, _ text: String, _ depth: Int = 0) -> AXUIElement? {
    if string(element, "AXRole") == role, text.isEmpty || label(element).contains(text) { return element }
    guard depth < 18 else { return nil }
    for child in children(element) { if let found = find(child, role, text, depth + 1) { return found } }
    return nil
}
func search(_ role: String, _ text: String) -> AXUIElement? {
    guard let app = current() else { return nil }
    let roots = (attribute(app, "AXWindows") as? [AXUIElement] ?? []) + ["AXFocusedWindow", "AXMainWindow"].compactMap { element(app, $0) } + children(app)
    for root in roots { if let found = find(root, role, text) { return found } }
    return nil
}
/// 네 언어 가운데 지금 보이는 이름의 단추
func button(_ names: [String]) -> AXUIElement? { names.lazy.compactMap { search("AXButton", $0) }.first }
let settingsNames = ["Settings…", "설정…", "設定…", "设置…"]
let quitNames = ["Quit", "종료", "終了", "退出"]
let restartNames = ["Restart Now", "지금 다시 시작", "今すぐ再起動", "立即重新启动"]
@discardableResult
func press(_ element: AXUIElement?) -> Bool {
    guard let element else { return false }
    return AXUIElementPerformAction(element, "AXPress" as CFString) == .success
}

struct Icon { let name: String; let frame: CGRect; let element: AXUIElement }
/// Mactatus의 메뉴바 아이콘(왼쪽부터)
func icons() -> [Icon] {
    guard let app = current(), let bar = element(app, "AXExtrasMenuBar") else { return [] }
    return children(bar).map { item in
        let text = label(item)
        let name = text.contains("Mactatus") ? "drawer" : text.contains("AI") ? "usage" : text.isEmpty ? "?" : "system"
        return Icon(name: name, frame: frame(item), element: item)
    }.sorted { $0.frame.minX < $1.frame.minX }
}
/// 다른 앱과 시스템의 메뉴바 아이콘까지(왼쪽부터)
func allIcons() -> [Icon] {
    var result = icons()
    for app in NSWorkspace.shared.runningApplications where app.bundleIdentifier != bundleID {
        let element = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(element, 0.3)
        guard let bar = attribute(element, "AXExtrasMenuBar") else { continue }
        for item in children(bar as! AXUIElement) {
            let name = [string(item, "AXIdentifier"), label(item)].first { !$0.isEmpty } ?? "?"
            result.append(Icon(name: "\(app.localizedName ?? "?"):\(name.prefix(24))", frame: frame(item), element: item))
        }
    }
    return result.sorted { $0.frame.minX < $1.frame.minX }
}
func describe(_ icons: [Icon]) -> String { icons.map { "\($0.name)@\(Int($0.frame.minX))+\(Int($0.frame.width))" }.joined(separator: "  ") }

// MARK: - 켜기·끄기

/// 다음에 켤 앱의 끄기 방법. 앞에 붙은 것이 없으면 앱이 하던 대로
func setMode(_ mode: String) {
    if mode.contains("/") {
        shell("/usr/bin/defaults", ["write", bundleID, "quit.mode", String(mode.split(separator: "/")[0])])
    } else {
        shell("/usr/bin/defaults", ["delete", bundleID, "quit.mode"])
    }
}
func killAll() {
    for _ in 1...5 where !pids().isEmpty {
        shell("/usr/bin/pkill", ["-9", "-x", "Mactatus"])
        pause(1)
    }
}
/// 켜고 메뉴바 아이콘 세 개가 나올 때까지 기다린다
func launch() -> pid_t? {
    if !pids().isEmpty { print("  켜기 전부터 켜져 있음: \(pids())"); killAll() }
    for _ in 1...4 {
        let output = shell("/usr/bin/open", [appPath])
        if !output.isEmpty { print("  open: \(output.prefix(200))") }
        let end = Date(timeIntervalSinceNow: 2)
        while pids().isEmpty, Date() < end { pause(0.1) }
        if !pids().isEmpty { break }
    }
    guard waitFor("메뉴바 아이콘 세 개", 15, { () -> Bool? in icons().count == 3 ? true : nil }) != nil else { return nil }
    return running()?.processIdentifier
}
func openSettings() -> Bool {
    guard let icon = icons().first(where: { $0.name == "usage" }) else { return false }
    press(icon.element)
    guard let settingsButton = waitFor("팝오버의 설정 단추", 8, { button(settingsNames) }) else { return false }
    press(settingsButton)
    return waitFor("설정 창", 8, { search("AXPopUpButton", "") }) != nil
}
/// 켜져 있는 음악 어댑터(perl)의 수
func adapters() -> Int { shell("/usr/bin/pgrep", ["-f", "mediaremote-adapter.pl"]).split(separator: "\n").count }
var adaptersSeen = 0, adaptersLeft = 0
struct Quit { let mode, front: String; let pid: pid_t; let asked, gone: Date; let again: pid_t?; let againAfter: Double }
var quits: [Quit] = []
/// 끄고 1.6초 동안 다시 켜지는지 지켜본다
@discardableResult
func quit(_ pid: pid_t, _ mode: String = "event") -> Quit {
    let front = NSWorkspace.shared.frontmostApplication?.localizedName ?? "-"
    let app = NSRunningApplication(processIdentifier: pid)
    var quitButton: AXUIElement?
    if action(mode).hasPrefix("button") {
        press(icons().first { $0.name == "usage" }?.element)
        quitButton = waitFor("팝오버의 종료 단추", 8, { button(quitNames) })
        pause(0.3)
    }
    if adapters() > 0 { adaptersSeen += 1 }
    let asked = Date()
    if action(mode).hasPrefix("signal") { kill(pid, SIGTERM) } else if let quitButton { press(quitButton) } else { app?.terminate() }
    while kill(pid, 0) == 0, Date().timeIntervalSince(asked) < 10 { usleep(1_000) }
    let gone = Date()
    if kill(pid, 0) == 0 { print("  ✕ 10초가 지나도 꺼지지 않음"); killAll() }
    var again: pid_t?, after = 0.0
    while again == nil, Date().timeIntervalSince(gone) < 1.6 {
        again = pids().first { $0 != pid }
        after = Date().timeIntervalSince(gone)
        usleep(5_000)
    }
    let result = Quit(mode: mode, front: front, pid: pid, asked: asked, gone: gone, again: again, againAfter: again == nil ? 0 : after)
    quits.append(result)
    if adapters() > 0 { adaptersLeft += 1 }
    if again != nil { killAll() }
    return result
}

// MARK: - 시스템 기록

func collectLog() {
    guard let first = quits.first, let last = quits.last else { return }
    let predicate = "process == 'MenuBarAgent' OR process == 'Mactatus' OR (process IN {'runningboardd','launchd','launchservicesd','ControlCenter','WindowManager','Dock','loginwindow'} AND eventMessage CONTAINS[c] 'mactatus')"
    let raw = "\(folder)/raw.log"
    let day = DateFormatter()
    day.locale = Locale(identifier: "en_US_POSIX")
    day.dateFormat = "yyyy-MM-dd HH:mm:ss"
    let command = "/usr/bin/log show --start '\(day.string(from: first.asked.addingTimeInterval(-2)))' --end '\(day.string(from: last.gone.addingTimeInterval(3)))' --style compact --info --predicate \"\(predicate)\" > '\(raw)' 2>&1"
    print("시스템 기록 모으기:", shell("/bin/sh", ["-c", command]))
    guard let text = try? String(contentsOfFile: raw, encoding: .utf8) else { print("기록을 못 읽음"); return }
    try? FileManager.default.removeItem(atPath: raw)
    // 끄기마다 앞뒤만 남긴다. 다시 켜진 것과 방법마다 처음 여섯 번은 모두, 나머지는 Mactatus가 나오는 줄만
    var seen: [String: Int] = [:]
    let windows = quits.map { quit -> (from: String, to: String, whole: Bool) in
        seen[quit.mode, default: 0] += 1
        return (stamp(quit.asked.addingTimeInterval(-0.25)), stamp(quit.gone.addingTimeInterval(quit.again == nil ? 0.8 : 1.2)), quit.again != nil || seen[quit.mode]! <= 6)
    }
    var output = "", index = 0, kept = 0
    var keeping = false
    for line in text.split(separator: "\n", omittingEmptySubsequences: true) {
        guard line.hasPrefix("20"), line.count > 24 else {
            if keeping, windows[min(index, windows.count - 1)].whole { output += "\(line)\n" }
            continue
        }
        let time = String(line.prefix(23))
        while index < windows.count, windows[index].to < time { index += 1 }
        guard index < windows.count else { break }
        keeping = time >= windows[index].from && (windows[index].whole || line.range(of: "mactatus", options: .caseInsensitive) != nil || line.contains("status-items"))
        if keeping { output += "\(line)\n"; kept += 1 }
    }
    try? output.write(toFile: "\(folder)/quit.log", atomically: true, encoding: .utf8)
    print("남긴 기록 \(kept)줄, \(output.utf8.count)바이트")
}

// MARK: - 시험 1: 설정 창을 연 채 끄기

print("macOS", ProcessInfo.processInfo.operatingSystemVersionString)
print("손쉬운 사용:", AXIsProcessTrusted(), "이벤트 보내기:", CGPreflightPostEventAccess(), "화면:", NSScreen.main.map { "\($0.frame)" } ?? "-")
killAll()
let quitModes = plan.filter { !["restart", "move", "move-restart"].contains(action($0.mode)) }
var left = quitModes
var number = 0
let deadline = started.addingTimeInterval(Double(CommandLine.arguments[4])! * 60)
while left.contains(where: { $0.times > 0 }), Date() < deadline {
    for index in left.indices where left[index].times > 0 && Date() < deadline {
        left[index].times -= 1
        number += 1
        let mode = left[index].mode
        setMode(mode)
        guard let pid = launch() else { killAll(); continue }
        if number == 1 { print("메뉴바:", describe(allIcons())) }
        // "event-plain"처럼 -plain이 붙으면 설정 창을 열지 않고 끈다
        if !mode.hasSuffix("-plain") { guard openSettings() else { killAll(); continue } }
        pause(0.4)
        let result = quit(pid, mode)
        print("\(number). \(mode) \(stamp(result.asked)) 앞의 앱 \(result.front), \(Int(result.gone.timeIntervalSince(result.asked) * 1000))ms에 꺼짐",
              result.again.map { "→ ! 다시 켜짐 \($0) \(Int(result.againAfter * 1000))ms 뒤" } ?? "")
    }
}
var table = "번호\t방법\t앞의 앱\tpid\t요청\t꺼짐\t다시 켜진 pid\t뒤(ms)\n"
for (index, quit) in quits.enumerated() {
    table += "\(index + 1)\t\(quit.mode)\t\(quit.front)\t\(quit.pid)\t\(stamp(quit.asked))\t\(stamp(quit.gone))\t\(quit.again.map(String.init) ?? "-")\t\(Int(quit.againAfter * 1000))\n"
}
try? table.write(toFile: "\(folder)/quits.tsv", atomically: true, encoding: .utf8)
for (mode, _) in quitModes {
    let mine = quits.filter { $0.mode == mode }
    let spent = mine.map { Int($0.gone.timeIntervalSince($0.asked) * 1000) }.sorted()
    print("## \(mode): \(mine.count)번 가운데 \(mine.filter { $0.again != nil }.count)번 저절로 다시 켜짐. 꺼지는 데 \(spent.first ?? 0)~\(spent.last ?? 0)ms(가운데 \(spent.isEmpty ? 0 : spent[spent.count / 2]))")
}
print("## 음악 어댑터: 끄기 전에 켜져 있던 것 \(adaptersSeen)번, 끈 뒤에 남은 것 \(adaptersLeft)번")
collectLog()

// MARK: - 시험 2: "지금 다시 시작"

/// 설정 창에서 언어를 고르고 "지금 다시 시작"을 누른다. 새로 켜진 앱의 번호
func restart(_ language: String) -> pid_t? {
    guard let old = running()?.processIdentifier, openSettings(), let popup = search("AXPopUpButton", "") else { return nil }
    press(popup)
    press(waitFor("\(language) 항목", 5) { () -> AXUIElement? in find(popup, "AXMenuItem", language) ?? search("AXMenuItem", language) })
    guard let restartButton = waitFor("다시 시작 단추", 5, { button(restartNames) }) else { return nil }
    pause(0.3)
    let asked = Date()
    press(restartButton)
    let found = waitFor("다시 켜진 앱", 15) { () -> pid_t? in pids().first { $0 != old } }
    let seconds = Date().timeIntervalSince(asked)
    pause(2.5)
    let alive = pids()
    guard let next = found, alive == [next] else { print("  ✕ 켜져 있는 앱: \(alive)"); return nil }
    guard waitFor("메뉴바 아이콘 세 개", 15, { () -> Bool? in icons().count == 3 ? true : nil }) != nil else { return nil }
    print("  \(old) → \(next), \(String(format: "%.1f", seconds))초")
    return next
}
let languages = [("日本語", "AI使用量"), ("한국어", "AI 사용량"), ("简体中文", "AI 用量"), ("English", "AI Usage")]
var restarted = 0
setMode("")
if times("restart") > 0, launch() != nil {
    for round in 0..<times("restart") {
        let (language, shown) = languages[round % languages.count]
        let pid = restart(language)
        let title = icons().first { $0.name == "usage" }.map { label($0.element) } ?? "-"
        let good = pid != nil && title.contains(shown)
        if good { restarted += 1 }
        print("  \(good ? "✓" : "✕") \(round + 1). \(language)로 다시 시작: \(title)")
        if !good { killAll(); shell("/usr/bin/defaults", ["delete", bundleID, "AppleLanguages"]); _ = launch() }
    }
    print("## 지금 다시 시작: \(times("restart"))번 가운데 \(restarted)번 고른 언어로 하나만 켜짐")
    killAll()
    shell("/usr/bin/defaults", ["delete", bundleID, "AppleLanguages"])
}

// MARK: - 시험 3: ⌘-끌기로 옮긴 자리

func post(_ type: CGEventType, _ point: CGPoint, _ flags: CGEventFlags) {
    guard let event = CGEvent(mouseEventSource: CGEventSource(stateID: .hidSystemState), mouseType: type, mouseCursorPosition: point, mouseButton: .left) else { return }
    event.flags = flags
    event.setIntegerValueField(.mouseEventClickState, value: 1)
    event.post(tap: .cghidEventTap)
}
func commandKey(_ down: Bool) {
    let event = CGEvent(keyboardEventSource: CGEventSource(stateID: .hidSystemState), virtualKey: 0x37, keyDown: down)
    event?.flags = down ? .maskCommand : []
    event?.post(tap: .cghidEventTap)
}
func drag(from start: CGPoint, to end: CGPoint) {
    commandKey(true)
    pause(0.05)
    post(.mouseMoved, start, .maskCommand)
    pause(0.1)
    post(.leftMouseDown, start, .maskCommand)
    pause(0.3)
    for step in 1...20 {
        let part = CGFloat(step) / 20
        post(.leftMouseDragged, CGPoint(x: start.x + (end.x - start.x) * part, y: start.y + (end.y - start.y) * part), .maskCommand)
        pause(0.03)
    }
    pause(0.3)
    post(.leftMouseUp, end, .maskCommand)
    pause(0.05)
    commandKey(false)
}
func savedPositions() -> String {
    shell("/usr/bin/defaults", ["read", bundleID]).split(separator: "\n").filter { $0.contains("NSStatusItem") }
        .map { $0.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "NSStatusItem ", with: "") }.joined(separator: " ")
}
func picture(_ name: String) { shell("/usr/sbin/screencapture", ["-x", "-R0,0,\(Int(NSScreen.main?.frame.width ?? 1024)),34", "\(folder)/\(name).png"]) }
/// 이름의 순서(다른 아이콘 포함). 자리를 알 수 없는 숨은 것은 뺀다
func order(_ icons: [Icon]) -> [String] { icons.filter { $0.frame.width > 0 }.map(\.name) }

var moves: [String] = []
for (mode, count) in plan where action(mode).hasPrefix("move") {
    for round in 1...count {
        let name = "\(mode.replacingOccurrences(of: "/", with: "-"))-\(round)"
        print("== 자리 \(name)")
        setMode(mode)
        guard let pid = launch() else { killAll(); continue }
        pause(1.2)
        let before = allIcons(), mine = icons()
        print("  처음:", describe(before))
        guard mine.count == 3 else { continue }
        // 맨 왼쪽 아이콘을 맨 오른쪽 아이콘 너머로 끈다
        let from = CGPoint(x: mine[0].frame.midX, y: mine[0].frame.midY)
        drag(from: from, to: CGPoint(x: mine[2].frame.maxX - 2, y: from.y))
        pause(1.2)
        let moved = allIcons(), kept = savedPositions()
        print("  \(mine[0].name)을(를) 옮긴 뒤:", describe(moved))
        print("  저장값:", kept)
        picture("\(name)-moved")
        if action(mode) == "move" {
            guard openSettings() else { killAll(); continue }
            pause(0.3)
            let result = quit(pid, "event")
            print("  끈 뒤 저장값:", savedPositions() == kept ? "그대로" : savedPositions(), result.again == nil ? "" : "(저절로 다시 켜짐)")
            guard launch() != nil else { killAll(); continue }
        } else {
            guard restart(languages[(round - 1) % 4].0) != nil else { killAll(); continue }
        }
        pause(1.2)
        let after = allIcons()
        print("  다시 켠 뒤:", describe(after))
        print("  저장값:", savedPositions() == kept ? "그대로" : savedPositions())
        picture("\(name)-after")
        moves.append("\(name): 옮겨짐 \(order(before) != order(moved)), 다시 켠 뒤 그대로 \(order(moved) == order(after)), 저장값 그대로 \(savedPositions() == kept)")
        print("  →", moves.last!)
        if let last = running()?.processIdentifier { quit(last) }
        shell("/usr/bin/defaults", ["delete", bundleID, "AppleLanguages"])
    }
}
moves.forEach { print("##", $0) }
killAll()
if FileManager.default.fileExists(atPath: "/tmp/mactatus-quit.log") {
    print("--- 앱이 남긴 기록(끝 30줄)")
    print(shell("/usr/bin/tail", ["-30", "/tmp/mactatus-quit.log"]))
    shell("/bin/cp", ["/tmp/mactatus-quit.log", "\(folder)/app.log"])
}

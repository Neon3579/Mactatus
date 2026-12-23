#!/bin/zsh
# 임시: 번역 도구 시험(probe.yml이 부른다)
set -u
ROOT=$PWD
OUT=$ROOT/out
mkdir -p "$OUT"

{
  sw_vers; xcodebuild -version; swift --version
  which jq python3; jq --version; python3 --version
  for command in "" compile sync print extract generate-symbols; do
    echo "=== xcstringstool $command --help"
    xcrun xcstringstool ${=command} --help
  done
} > "$OUT/tools.txt" 2>&1

# 시스템에 들어 있는 번역 파일에서 정식 이름 찾기
( time python3 -I .github/names.py "$OUT/names.txt" ) > "$OUT/names-log.txt" 2>&1 &
NAMES=$!

# macOS에 원래 들어 있는 도구와, 소스를 가볍게 훑어 뽑는 방법(extract)
{
  ls -l /usr/bin/jq /usr/bin/python3; /usr/bin/jq --version; /usr/bin/python3 --version
  print 'import Foundation\nlet d = try! JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))) as! [String: Any]\nprint(d.count)' > /tmp/t.swift
  echo '{"a": 1}' > /tmp/t.json
  time xcrun swift /tmp/t.swift /tmp/t.json
  time xcrun swift /tmp/t.swift /tmp/t.json
} > "$OUT/system-tools.txt" 2>&1
mkdir -p "$OUT/extracted"
xcrun xcstringstool extract --modern-localizable-strings --SwiftUI --all-potential-swift-keys --output-directory "$OUT/extracted" $(git ls-files App Packages | grep '\.swift$' | grep -v /Tests/) > "$OUT/extract.txt" 2>&1
echo "끝: $?" >> "$OUT/extract.txt"

# 작은 시험 패키지
P=$ROOT/probe-package
mkdir -p $P/Sources/Lib $P/Sources/Probe $P/strings
cat > $P/Package.swift <<'SWIFT'
// swift-tools-version: 6.2
import PackageDescription
let package = Package(name: "Probe", platforms: [.macOS("26.0")], targets: [
    .target(name: "Lib"),
    .executableTarget(name: "Probe", dependencies: ["Lib"]),
], swiftLanguageModes: [.v6])
SWIFT
cat > $P/Sources/Lib/Lib.swift <<'SWIFT'
import Foundation
import SwiftUI

public func libPlain() -> String { String(localized: "라이브러리 글자") }
public func libCount(_ n: Int) -> String { String(localized: "\(n)개 담음") }
public func libMissing() -> String { String(localized: "번역이 빠진 글자") }
public func libUnknown() -> String { String(localized: "목록에 없는 글자") }
public func libDefault() -> String { String(localized: "memory.wired", defaultValue: "고정", comment: "메모리") }
public func libDefaultCount(_ n: Int) -> String { String(localized: "count.key", defaultValue: "\(n)개 있음") }
public func libPair(_ name: String, _ n: Int) -> String { String(localized: "\(name) 외 \(n)개") }
public func libPercent(_ n: Int) -> String { String(localized: "한도 \(n)% 사용") }
public func libQuote() -> String { String(localized: "\"메뉴 막대에서 허용\"에서\n끄세요 100%") }
public func libTernary(_ on: Bool) -> String { on ? String(localized: "켬") : String(localized: "끔") }
public func libTernaryInside(_ on: Bool) -> String { String(localized: on ? "안쪽 켬" : "안쪽 끔") }
public func libResource(_ resource: LocalizedStringResource) -> String { String(localized: resource) }

public struct LibView: View {
    let on: Bool
    let n: Int
    let text: String
    public init(on: Bool, n: Int, text: String) { self.on = on; self.n = n; self.text = text }
    public var body: some View {
        VStack {
            Text(on ? "화면 켬" : "화면 끔")
            Text(n == 0 ? "화면 숨김" : "화면 \(n)개")
            Text(Optional(n).map { "\($0)%" } ?? "충전 중")
            Button(on ? "고정 풀기" : "고정") {}
            Label("라벨", systemImage: "bolt").accessibilityLabel(on ? "재생 중" : "일시 정지")
            Stepper("주의: \(n)%", value: .constant(1))
            Stepper(n == 0 ? "CPU 숨김" : "CPU \(n)개", value: .constant(1))
            LabeledContent("버전", value: text)
            LabeledContent("버전 둘", value: Bundle.main.infoDictionary?["x"] as? String ?? "개발 빌드")
            Text(verbatim: "번역 안 함")
        }
        VStack {
            Text(text)
            Text("\(text) 열기").help("\(Optional(text) ?? "앱") 도움말")
            Text(LocalizedStringResource("memory.wired2", defaultValue: "고정 둘"))
            step("단계 제목", "단계 설명 \(n)")
            header(title: "머리 제목", value: "\(n)% 남음")
            TextField("검색", text: .constant(""))
            Section("구역") { Toggle("켜기", isOn: .constant(true)) }
            Picker("고르기", selection: .constant(1)) { ForEach([1, 3], id: \.self) { Text("\($0)분").tag($0) } }
        }
        .navigationTitle("일반")
    }
    func step(_ a: LocalizedStringKey, _ b: LocalizedStringKey) -> some View { Text(a) }
    func header(title: LocalizedStringResource, value: LocalizedStringResource) -> some View { Text(title) }
}
SWIFT
cat > $P/Sources/Probe/main.swift <<'SWIFT'
import AppKit
import Foundation
import Lib
import SwiftUI

let bundle = Bundle.main
if CommandLine.arguments.contains("--list") {
    print("localizations", bundle.localizations, "preferred", bundle.preferredLocalizations, "dev", bundle.developmentLocalization ?? "-", "locale", Locale.current.identifier)
    print("1", libPlain()); print("2", libCount(1), "/", libCount(3), "/", libCount(12345)); print("3", libMissing()); print("4", libUnknown())
    print("5", libDefault(), "/", libDefaultCount(1), "/", libDefaultCount(2)); print("6", libPair("파일.pdf", 2)); print("7", libPercent(80)); print("8", libQuote())
    print("9", libTernary(true), libTernaryInside(true)); print("10", libResource("라이브러리 글자"), libResource("\(3)개 담음"))
    for text in [Text("라이브러리 글자"), Text(CommandLine.arguments.count > 1 ? "화면 켬" : "화면 끔"), Text(libPlain())] { print("text", String(describing: text)) }
    for preference in ["ko-KR", "en-KR", "en", "ja-JP", "zh-Hans-CN", "zh-Hans-KR", "zh-Hant-TW", "zh-Hant-HK", "fr-FR", "zh-CN", "zh"] {
        print("pref", preference, Bundle.preferredLocalizations(from: ["ko", "en", "ja", "zh-Hans"], forPreferences: [preference]))
    }
    print("domain", UserDefaults.standard.persistentDomain(forName: bundle.bundleIdentifier ?? "?")?["AppleLanguages"] ?? "nil",
          "global", UserDefaults.standard.persistentDomain(forName: UserDefaults.globalDomain)?["AppleLanguages"] ?? "nil",
          "standard", UserDefaults.standard.object(forKey: "AppleLanguages") ?? "nil")
    exit(0)
}
if let index = CommandLine.arguments.firstIndex(of: "--set") {
    let value = CommandLine.arguments[index + 1]
    if value == "-" { UserDefaults.standard.removeObject(forKey: "AppleLanguages") } else { UserDefaults.standard.set([value], forKey: "AppleLanguages") }
    exit(0)
}

/// 다시 시작 시험: 켜질 때마다 한 줄 적고, "relaunch"를 받았으면 스스로 다시 켠다
@MainActor final class Delegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ note: Notification) {
        let log = "/tmp/probe-relaunch.txt"
        let line = "\(Date().timeIntervalSince1970) pid \(ProcessInfo.processInfo.processIdentifier) parent \(getppid()) args \(CommandLine.arguments.dropFirst()) lang \(Bundle.main.preferredLocalizations)\n"
        let old = (try? String(contentsOfFile: log, encoding: .utf8)) ?? ""
        try? (old + line).write(toFile: log, atomically: true, encoding: .utf8)
        if CommandLine.arguments.contains("relaunch") {
            UserDefaults.standard.set(["ja"], forKey: "AppleLanguages")
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/bin/sh")
            process.arguments = ["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.1; done; open \"$2\"", "sh", "\(ProcessInfo.processInfo.processIdentifier)", Bundle.main.bundlePath]
            try? process.run()
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { NSApp.terminate(nil) }
    }
}
let app = NSApplication.shared
let delegate = Delegate()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
SWIFT
cat > $P/Localizable.xcstrings <<'JSON'
{
  "sourceLanguage" : "ko",
  "strings" : {
    "라이브러리 글자" : { "localizations" : {
      "en" : { "stringUnit" : { "state" : "translated", "value" : "Library text" } },
      "ja" : { "stringUnit" : { "state" : "translated", "value" : "ライブラリの文字" } },
      "zh-Hans" : { "stringUnit" : { "state" : "translated", "value" : "库文本" } } } },
    "%lld개 담음" : { "comment" : "개수", "localizations" : {
      "en" : { "variations" : { "plural" : { "one" : { "stringUnit" : { "state" : "translated", "value" : "Added %lld file" } }, "other" : { "stringUnit" : { "state" : "translated", "value" : "Added %lld files" } } } } },
      "ja" : { "stringUnit" : { "state" : "translated", "value" : "%lld個入れました" } } } },
    "번역이 빠진 글자" : { "localizations" : { "ja" : { "stringUnit" : { "state" : "translated", "value" : "日本語だけ" } } } },
    "memory.wired" : { "extractionState" : "extracted_with_value", "localizations" : {
      "ko" : { "stringUnit" : { "state" : "new", "value" : "고정" } },
      "en" : { "stringUnit" : { "state" : "translated", "value" : "Wired" } } } },
    "%@ 외 %lld개" : { "localizations" : { "en" : { "stringUnit" : { "state" : "translated", "value" : "%1$@ and %2$lld more" } } } },
    "한도 %lld%% 사용" : { "localizations" : { "en" : { "stringUnit" : { "state" : "translated", "value" : "%lld%% of the limit used" } } } },
    "\"메뉴 막대에서 허용\"에서\n끄세요 100%" : { "localizations" : { "en" : { "stringUnit" : { "state" : "translated", "value" : "Turn off in “Allow in Menu Bar” 100%" } } } },
    "안쪽 켬" : { "localizations" : { "en" : { "stringUnit" : { "state" : "translated", "value" : "Inner on" } } } },
    "켬" : { "localizations" : { "en" : { "stringUnit" : { "state" : "translated", "value" : "On" } } } }
  },
  "version" : "1.0"
}
JSON
cat > $P/InfoPlist.xcstrings <<'JSON'
{
  "sourceLanguage" : "ko",
  "strings" : {
    "NSBluetoothAlwaysUsageDescription" : { "extractionState" : "extracted_with_value", "localizations" : {
      "ko" : { "stringUnit" : { "state" : "new", "value" : "블루투스 설명" } },
      "en" : { "stringUnit" : { "state" : "translated", "value" : "Bluetooth description" } } } }
  },
  "version" : "1.0"
}
JSON
(
  cd $P
  swift build -c release -Xswiftc -emit-localized-strings -Xswiftc -emit-localized-strings-path -Xswiftc $P/strings > "$OUT/probe-build.txt" 2>&1
  echo "끝: $?" >> "$OUT/probe-build.txt"
  cp -R strings "$OUT/probe-strings"
  # 번역 파일로 바꾸기
  mkdir -p "$OUT/compiled"
  for file in Localizable InfoPlist; do xcrun xcstringstool compile $file.xcstrings --output-directory "$OUT/compiled"; done > "$OUT/compile.txt" 2>&1
  echo "끝: $?" >> "$OUT/compile.txt"
  find "$OUT/compiled" -type f | sort >> "$OUT/compile.txt"
  for file in $(find "$OUT/compiled" -type f | sort); do echo "--- $file"; file "$file"; plutil -p "$file"; done >> "$OUT/compile.txt" 2>&1
  # 소스에서 새 글자 넣기(sync)
  mkdir -p "$OUT/synced" "$OUT/synced2"
  cp Localizable.xcstrings "$OUT/synced/"
  xcrun xcstringstool sync "$OUT/synced/Localizable.xcstrings" --stringsdata $(find strings -name '*.stringsdata') > "$OUT/sync.txt" 2>&1
  echo "끝: $?" >> "$OUT/sync.txt"
  # 두 번 해도 그대로인지
  cp "$OUT/synced/Localizable.xcstrings" "$OUT/synced2/"
  xcrun xcstringstool sync "$OUT/synced2/Localizable.xcstrings" --stringsdata $(find strings -name '*.stringsdata') >> "$OUT/sync.txt" 2>&1
  cmp "$OUT/synced/Localizable.xcstrings" "$OUT/synced2/Localizable.xcstrings" >> "$OUT/sync.txt" 2>&1 && echo "두 번째도 같음" >> "$OUT/sync.txt"
  mkdir -p "$OUT/compiled-synced"; xcrun xcstringstool compile "$OUT/synced/Localizable.xcstrings" --output-directory "$OUT/compiled-synced" >> "$OUT/sync.txt" 2>&1
  # 앱 묶음 네 가지: 개발 언어 ko/en, ko.lproj의 Localizable이 있을 때/없을 때
  BIN=$(swift build -c release --show-bin-path)
  for region in ko en; do
    for table in with without; do
      APP=$P/apps/$region-$table/Probe.app
      mkdir -p $APP/Contents/MacOS $APP/Contents/Resources
      cp $BIN/Probe $APP/Contents/MacOS/Probe
      cp -R "$OUT/compiled/" $APP/Contents/Resources/
      [[ $table == without ]] && rm -f $APP/Contents/Resources/ko.lproj/Localizable.strings*
      cat > $APP/Contents/Info.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>app.mactatus.probe.$region$table</string>
<key>CFBundleName</key><string>Probe</string><key>CFBundleExecutable</key><string>Probe</string>
<key>CFBundlePackageType</key><string>APPL</string><key>CFBundleVersion</key><string>1</string>
<key>CFBundleDevelopmentRegion</key><string>$region</string>
<key>CFBundleLocalizations</key><array><string>ko</string><string>en</string><string>ja</string><string>zh-Hans</string></array>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
      codesign --force --sign - $APP
      for language in ko ko-KR en ja zh-Hans fr; do
        echo "=== region $region, ko table $table, language $language"
        $APP/Contents/MacOS/Probe --list -AppleLanguages "($language)"
      done
    done
  done > "$OUT/lookup.txt" 2>&1
  APP=$P/apps/en-with/Probe.app
  {
    echo "=== 저장한 언어"; $APP/Contents/MacOS/Probe --set en-KR; $APP/Contents/MacOS/Probe --list | grep -E '^(localizations|1 |domain)'
    $APP/Contents/MacOS/Probe --set zh-Hans; $APP/Contents/MacOS/Probe --list | grep -E '^(localizations|1 |domain)'
    $APP/Contents/MacOS/Probe --set -; $APP/Contents/MacOS/Probe --list | grep -E '^(localizations|1 |domain)'
    echo "=== 다시 시작"; rm -f /tmp/probe-relaunch.txt; open $APP --args relaunch; sleep 8; cat /tmp/probe-relaunch.txt
    defaults read app.mactatus.probe.enwith
  } > "$OUT/relaunch.txt" 2>&1
) 
wait $NAMES
ls -R "$OUT" | head -100
tail -3 "$OUT/names-log.txt" "$OUT/probe-build.txt"

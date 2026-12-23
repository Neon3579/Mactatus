// 화면 글자의 번역이 빠지지 않았는지 확인한다(scripts/build.sh release가 부른다).
// 사용: xcrun swift scripts/check-strings.swift <컴파일러가 뽑은 글자 폴더> <앱 묶음>
//
// 1. 소스의 한국어 문구는 모두 번역 대상이다. 로그(Log.…)와 "번역 안 함"이라고 적은 줄만 뺀다
// 2. 번역 대상은 Support/Localizable.xcstrings에 네 언어가 모두 있고, 값이 들어갈 자리(%lld, %@)가 서로 같다
// 3. 쓰지 않는 번역은 남기지 않는다
// 4. 앱 묶음의 번역 파일에도 모두 들어 있다
import Foundation

let languages = ["ko", "en", "ja", "zh-Hans"]
guard CommandLine.arguments.count == 3 else {
    print("사용: xcrun swift scripts/check-strings.swift <컴파일러가 뽑은 글자 폴더> <앱 묶음>")
    exit(2)
}
let extractedFolder = URL(fileURLWithPath: CommandLine.arguments[1])
let resources = URL(fileURLWithPath: CommandLine.arguments[2]).appendingPathComponent("Contents/Resources")

var problems: [String] = []
func stopIfAnyProblem() {
    guard !problems.isEmpty else { return }
    print("번역에 고칠 곳이 \(problems.count)개 있어요.")
    problems.forEach { print("- \($0)") }
    exit(1)
}

/// 확인할 자료를 읽을 수 없을 때(Xcode가 바뀌면 그럴 수 있다). 번역이 틀린 것은 아니므로 자동 검사에서만 멈춘다
func giveUp(_ reason: String) -> Never {
    print("번역을 확인하지 못했어요. \(reason)")
    exit(ProcessInfo.processInfo.environment["CI"] == nil ? 0 : 1)
}

func hasKorean(_ text: String) -> Bool { text.unicodeScalars.contains { (0xAC00...0xD7A3).contains($0.value) } }

func propertyList(_ url: URL) -> [String: Any] {
    guard let data = try? Data(contentsOf: url) else { return [:] }
    return (try? PropertyListSerialization.propertyList(from: data, format: nil)) as? [String: Any] ?? [:]
}

/// 값이 들어가는 자리: "%@ 외 %lld개" → [1: "@", 2: "lld"]
func placeholders(_ text: String) -> [Int: String] {
    var result: [Int: String] = [:]
    for match in text.matches(of: #/%%|%(?:(\d+)\$)?(@|lld|llu|lf|d|f)/#) {
        guard let type = match.output.2 else { continue }
        result[match.output.1.flatMap { Int($0) } ?? result.count + 1] = String(type)
    }
    return result
}

// MARK: - 소스

/// Swift 소스에서 문자열을 찾는다. 값이 들어가는 자리 \(…)는 "%?"로 바꾸고, 그 안의 문자열도 따로 센다.
struct SourceScanner {
    private let text: [Character]
    private var index = 0
    private var line = 1
    private(set) var strings: [(line: Int, text: String)] = []

    init(_ source: String) {
        text = Array(source)
        readCode(insideParentheses: false)
    }

    private func starts(with prefix: String) -> Bool { text[index...].starts(with: prefix) }

    private mutating func advance(_ count: Int = 1) {
        for _ in 0..<min(count, text.count - index) {
            if text[index].isNewline { line += 1 }
            index += 1
        }
    }

    private mutating func readCode(insideParentheses: Bool) {
        var depth = 0
        while index < text.count {
            let hashes = text[index...].prefix { $0 == "#" }.count
            if starts(with: "//") {
                while index < text.count, !text[index].isNewline { advance() }
            } else if starts(with: "/*") {
                skipComment()
            } else if index + hashes < text.count, text[index + hashes] == "\"" {
                readString(hashes: hashes)
            } else {
                if insideParentheses, text[index] == "(" { depth += 1 }
                if insideParentheses, text[index] == ")" {
                    if depth == 0 { return advance() }
                    depth -= 1
                }
                advance()
            }
        }
    }

    private mutating func skipComment() {
        var depth = 0
        repeat {
            if starts(with: "/*") { depth += 1; advance(2) } else if starts(with: "*/") { depth -= 1; advance(2) } else { advance() }
        } while depth > 0 && index < text.count
    }

    private mutating func readString(hashes: Int) {
        let start = line
        advance(hashes)
        let quotes = starts(with: "\"\"\"") ? "\"\"\"" : "\""
        advance(quotes.count)
        let pounds = String(repeating: "#", count: hashes)
        let close = quotes + pounds, escape = "\\" + pounds
        var parts = [""]
        while index < text.count, !starts(with: close) {
            guard starts(with: escape) else {
                parts[parts.count - 1].append(text[index])
                advance()
                continue
            }
            advance(escape.count)
            let escaped = text[index]
            advance()
            switch escaped {
            case "(":
                readCode(insideParentheses: true)
                parts.append("")
            case "n": parts[parts.count - 1].append("\n")
            case "t": parts[parts.count - 1].append("\t")
            default: parts[parts.count - 1].append(escaped)
            }
        }
        advance(close.count)
        // 컴파일러도 값이 들어가는 문구에서만 %를 %%로 적는다
        strings.append((start, parts.count == 1 ? parts[0] : parts.map { $0.replacing("%", with: "%%") }.joined(separator: "%?")))
    }
}

/// 컴파일러가 소스 파일마다 하나씩 내놓는 목록(-emit-localized-strings)
struct ExtractedStrings: Decodable {
    struct Entry: Decodable {
        struct Location: Decodable { let startingLine: Int }
        let key: String
        /// 열쇠를 따로 둔 문구(defaultValue)의 한국어
        let value: String?
        /// 저장 프로퍼티의 처음 값(let title = String(localized: …))에는 없다
        let location: Location?
        var korean: String { value ?? key }
    }
    let tables: [String: [Entry]]
}

func comparable(_ text: String) -> String {
    text.replacing(#/%%|%(?:\d+\$)?(?:@|lld|llu|lf|d|f)/#) { $0.output == "%%" ? "%%" : "%?" }.filter { !$0.isWhitespace }
}

func extracted(from path: String) -> URL {
    extractedFolder.appendingPathComponent((path as NSString).lastPathComponent).deletingPathExtension().appendingPathExtension("stringsdata")
}

var sources: [String] = []
for folder in ["App"] + (try FileManager.default.contentsOfDirectory(atPath: "Packages")).map({ "Packages/\($0)/Sources" }) {
    for case let path as String in FileManager.default.enumerator(atPath: folder) ?? .init() where path.hasSuffix(".swift") {
        sources.append("\(folder)/\(path)")
    }
}
if !sources.contains(where: { FileManager.default.fileExists(atPath: extracted(from: $0).path) }) {
    giveUp("\(extractedFolder.path)에 컴파일러가 뽑은 글자가 없어요.")
}
for (name, paths) in Dictionary(grouping: sources, by: { ($0 as NSString).lastPathComponent }) where paths.count > 1 {
    problems.append("\(paths.sorted().joined(separator: ", ")): 파일 이름이 같으면 컴파일러가 뽑은 글자가 \(name) 하나로 섞여요. 이름을 바꿔 주세요.")
}

/// 번역 열쇠 → 소스의 한국어
var used: [String: String] = [:]
for path in sources.sorted() {
    guard let data = try? Data(contentsOf: extracted(from: path)) else {
        problems.append("\(path): 컴파일러가 뽑은 글자가 없어요. .build 폴더를 지우고 다시 빌드해 주세요.")
        continue
    }
    let entries: [ExtractedStrings.Entry]
    do {
        entries = try JSONDecoder().decode(ExtractedStrings.self, from: data).tables.values.flatMap { $0 }
    } catch {
        giveUp("\(extracted(from: path).path)의 형식이 달라요: \(error)")
    }
    for entry in entries where hasKorean(entry.korean) || entry.value != nil {
        if let other = used[entry.key], other != entry.korean {
            problems.append("\(path):\(entry.location?.startingLine ?? 0): 한 열쇠를 다른 문구에도 써요: \"\(entry.key)\"(\(other), \(entry.korean))")
        }
        used[entry.key] = entry.korean
    }
    let translated = Set(entries.map { "\($0.location?.startingLine ?? 0) \(comparable($0.korean))" })
    let source = try String(contentsOfFile: path, encoding: .utf8)
    let lines = source.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
    for string in SourceScanner(source).strings where hasKorean(string.text) {
        let line = lines[string.line - 1]
        if line.contains("Log.") || line.contains("번역 안 함") { continue }
        if translated.isDisjoint(with: [string.line, 0].map { "\($0) \(comparable(string.text))" }) {
            problems.append("\(path):\(string.line): 번역되지 않는 문구예요. String(localized:)로 감싸거나, 화면에 나오지 않으면 그 줄에 \"번역 안 함\"이라고 적어 주세요: \"\(string.text)\"")
        }
    }
}
stopIfAnyProblem()

// MARK: - 번역

struct Catalog: Decodable {
    struct Unit: Decodable { let value: String }
    struct Form: Decodable { let stringUnit: Unit }
    struct Variations: Decodable { let plural: [String: Form] }
    struct Substitution: Decodable {
        let argNum: Int
        let formatSpecifier: String
        let variations: Variations
    }
    struct Localization: Decodable {
        let stringUnit: Unit?
        let variations: Variations?
        let substitutions: [String: Substitution]?

        /// 화면에 나올 수 있는 문장들(단수·복수)
        var texts: [String] {
            if let plural = variations?.plural { return plural.values.map(\.stringUnit.value) }
            guard let text = stringUnit?.value else { return [] }
            guard let substitutions else { return [text] }
            return ["one", "other"].map { category in
                substitutions.reduce(text) { text, substitution in
                    let (name, rule) = substitution
                    let form = (rule.variations.plural[category] ?? rule.variations.plural["other"])?.stringUnit.value ?? ""
                    return text.replacing("%#@\(name)@", with: form.replacing("%arg", with: "%\(rule.argNum)$\(rule.formatSpecifier)"))
                }
            }
        }
    }
    struct Entry: Decodable { let localizations: [String: Localization] }
    let strings: [String: Entry]
}

func check(table: String, expected: [String: String]) throws {
    let path = "Support/\(table).xcstrings"
    let catalog = try JSONDecoder().decode(Catalog.self, from: Data(contentsOf: URL(fileURLWithPath: path))).strings
    for (key, korean) in expected.sorted(by: { $0.key < $1.key }) {
        guard let entry = catalog[key] else {
            problems.append("\(path): 번역이 없어요: \"\(key)\"")
            continue
        }
        for language in languages {
            let texts = entry.localizations[language]?.texts ?? []
            if texts.isEmpty || texts.contains("") {
                problems.append("\(path): \(language) 번역이 없어요: \"\(key)\"")
            } else if language == "ko" {
                if texts != [korean] { problems.append("\(path): 한국어가 소스와 달라요: \"\(key)\"(\(texts[0]))") }
            } else if texts.contains(where: hasKorean) {
                problems.append("\(path): \(language) 번역에 한국어가 남아 있어요: \"\(key)\"")
            } else if let wrong = texts.first(where: { placeholders($0) != placeholders(korean) }) {
                problems.append("\(path): \(language) 번역은 값이 들어갈 자리가 달라요: \"\(key)\"(\(wrong))")
            }
        }
    }
    for key in Set(catalog.keys).subtracting(expected.keys).sorted() {
        problems.append("\(path): 이제 쓰지 않는 번역이에요. 지워 주세요: \"\(key)\"")
    }
    // 앱 묶음에 들어간 파일(단수·복수가 있는 문구는 .stringsdict에 따로 있다)
    for language in languages {
        let folder = resources.appendingPathComponent("\(language).lproj")
        let compiled = ["strings", "stringsdict"].flatMap { type in
            propertyList(folder.appendingPathComponent("\(table).\(type)")).keys
        }
        let missing = Set(expected.keys).subtracting(compiled)
        if !missing.isEmpty { problems.append("\(folder.path): \(table)에 들어가지 않은 번역이 \(missing.count)개 있어요: \(missing.sorted().prefix(3))") }
    }
}
try check(table: "Localizable", expected: used)

// 권한을 물을 때 나오는 설명과 저작권 표시. Info.plist에는 영어가, 번역 파일에는 네 언어가 들어 있다
let infoKeys = propertyList(URL(fileURLWithPath: "Support/Info.plist")).keys.filter { $0.hasSuffix("UsageDescription") || $0 == "NSHumanReadableCopyright" }
let infoCatalog = try JSONDecoder().decode(Catalog.self, from: Data(contentsOf: URL(fileURLWithPath: "Support/InfoPlist.xcstrings"))).strings
try check(table: "InfoPlist", expected: Dictionary(uniqueKeysWithValues: infoKeys.map { key in
    (key, infoCatalog[key]?.localizations["ko"]?.texts.first ?? "")
}))

stopIfAnyProblem()
print("번역 확인: \(used.count)개")

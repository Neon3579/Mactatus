import Foundation

/// Claude Code 로컬 로그(JSONL)에서 오늘 쓴 토큰을 센다. 대화 내용은 읽지 않고 `usage`만 본다.
/// 바뀐 파일만 다시 읽도록 파일별 결과를 캐시한다.
actor ClaudeLocalUsage {
    private struct FileTotals {
        var modified: Date
        var day: Date
        var outputTokens = 0
        var inputTokens = 0
        var messages = 0
        var seen: Set<String> = []
    }

    private let home: URL
    private var cache: [String: FileTotals] = [:]

    init(home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        self.home = home
    }

    func todayNotes(now: Date = Date()) -> [String] {
        let today = Calendar.current.startOfDay(for: now)
        let fm = FileManager.default
        var output = 0, input = 0, messages = 0
        var live: Set<String> = []

        for path in Self.recentLogFiles(home: home, since: today) {
            live.insert(path)
            guard let modified = (try? fm.attributesOfItem(atPath: path))?[.modificationDate] as? Date else { continue }
            let totals: FileTotals
            if let cached = cache[path], cached.modified == modified, cached.day == today {
                totals = cached
            } else {
                totals = Self.read(path: path, modified: modified, today: today)
                cache[path] = totals
            }
            output = Self.sum(output, totals.outputTokens)
            input = Self.sum(input, totals.inputTokens)
            messages += totals.messages
        }
        cache = cache.filter { live.contains($0.key) }
        guard messages > 0 else { return [] }
        return [String(localized: "오늘: 응답 \(messages)개 · 입력 \(UsageFormat.compactNumber(input)) · 출력 \(UsageFormat.compactNumber(output)) 토큰")]
    }

    private static func read(path: String, modified: Date, today: Date) -> FileTotals {
        var totals = FileTotals(modified: modified, day: today)
        guard let handle = FileHandle(forReadingAtPath: path) else {
            totals.modified = .distantPast
            return totals
        }
        defer { try? handle.close() }
        let iso = ISO8601DateFormatter()
        iso.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        var lines = JSONLines()
        func consume(_ line: Data) {
            if line.count > 20 { countLine(line, into: &totals, iso: iso, today: today) }
        }
        do {
            while let chunk = try handle.read(upToCount: 64 * 1024), !chunk.isEmpty {
                lines.append(chunk, onLine: consume)
            }
            lines.finish(onLine: consume)
        } catch {
            // 다음 갱신에서 같은 파일을 다시 읽는다.
            totals.modified = .distantPast
        }
        return totals
    }

    private static func sum(_ a: Int, _ b: Int) -> Int {
        let (total, overflow) = a.addingReportingOverflow(b)
        return overflow ? Int.max : total
    }

    private static func countLine(_ line: Data, into totals: inout FileTotals, iso: ISO8601DateFormatter, today: Date) {
        // 빠른 걸러내기: usage가 없는 줄은 JSON을 풀지 않는다
        guard line.firstRange(of: Data(#""usage""#.utf8)) != nil,
              let row = (try? JSONSerialization.jsonObject(with: line)) as? [String: Any],
              row["type"] as? String == "assistant",
              let message = row["message"] as? [String: Any],
              let usage = message["usage"] as? [String: Any],
              let stamp = (row["timestamp"] as? String).flatMap(iso.date(from:)),
              stamp >= today else { return }
        func tokens(_ key: String) -> Int { max(0, usage[key] as? Int ?? 0) }
        let output = tokens("output_tokens")
        let input = sum(tokens("input_tokens"), tokens("cache_creation_input_tokens"))
        // ID가 둘 다 없으면 타임스탬프·토큰으로 구분한다(키가 "|"로 겹치지 않게).
        let id = message["id"] as? String ?? ""
        let request = row["requestId"] as? String ?? ""
        let key = (!id.isEmpty || !request.isEmpty) ? "\(id)|\(request)" : "anon|\(row["timestamp"] as? String ?? "")|\(input)|\(output)"
        guard totals.seen.insert(key).inserted else { return }
        totals.outputTokens = sum(totals.outputTokens, output)
        totals.inputTokens = sum(totals.inputTokens, input)
        totals.messages += 1
    }

    /// CLI와 데스크톱 앱 세션 로그 중 오늘 수정된 파일.
    private static func recentLogFiles(home: URL, since day: Date) -> [String] {
        let fm = FileManager.default
        var roots = [home.appendingPathComponent(".claude/projects"), home.appendingPathComponent(".config/claude/projects")]
        let appSupport = home.appendingPathComponent("Library/Application Support/Claude")
        for sub in ["local-agent-mode-sessions", "claude-code-sessions"] {
            roots += findProjectDirs(under: appSupport.appendingPathComponent(sub))
        }
        var files: [String] = []
        for root in roots {
            guard let walker = fm.enumerator(at: root, includingPropertiesForKeys: [.contentModificationDateKey, .isRegularFileKey]) else { continue }
            for case let url as URL in walker where url.pathExtension == "jsonl" {
                guard let values = try? url.resourceValues(forKeys: [.contentModificationDateKey, .isRegularFileKey, .isSymbolicLinkKey]),
                      values.isRegularFile == true, values.isSymbolicLink != true else { continue }
                if let modified = values.contentModificationDate, modified >= day { files.append(url.path) }
            }
        }
        return files
    }

    /// 데스크톱 앱 세션 폴더 안의 `.claude/projects`들.
    private static func findProjectDirs(under base: URL) -> [URL] {
        guard let walker = FileManager.default.enumerator(at: base, includingPropertiesForKeys: [.isDirectoryKey]) else { return [] }
        var result: [URL] = []
        for case let url as URL in walker where url.lastPathComponent == "projects" && url.deletingLastPathComponent().lastPathComponent == ".claude" {
            result.append(url)
            walker.skipDescendants()
        }
        return result
    }
}

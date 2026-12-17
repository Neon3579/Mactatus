// 비공식: Antigravity 앱의 로컬 language_server(RetrieveUserQuotaSummary·GetUserStatus).
// 실행 인자 --csrf_token으로 토큰을 받던 방식은 macOS 27.0.1에서 확인(2026-10).
// Antigravity 2.34부터 토큰을 환경 변수로 넘기는 방식은 외부 보고(2026-12)를 근거로 만들었고, 이 맥에서는 아직 확인하지 못했다.
import CoreKit
import Darwin
import Foundation

/// Antigravity 앱(IDE·CLI 아님)이 띄운 language_server에 한도를 묻는다.
/// - 접속 토큰(CSRF): 실행 인자 `--csrf_token`(예전 버전) → 환경 변수 `ANTIGRAVITY_SERVER_CSRF_TOKEN`(2.34 이후 보고)
///   → `~/.gemini/antigravity/daemon/*.json`의 `csrfToken`(Windows 2.38에서 보고된 파일) 순서로 찾는다
/// - 포트: 실행 때 정해지므로(`--https_server_port 0`) 그 프로세스가 열어 둔 포트를 lsof로 찾는다
/// 토큰은 메모리에서만 쓰고, 토큰을 가진 그 프로세스가 연 루프백 포트로만 보낸다.
enum AntigravityQuota {
    static let tokenVariable = "ANTIGRAVITY_SERVER_CSRF_TOKEN"

    /// 실행 중인 Antigravity 앱 language_server(토큰을 못 찾았으면 csrf가 nil).
    struct Candidate {
        let pid: pid_t
        let csrf: String?
    }

    /// 접속할 루프백 주소. host는 URL에 그대로 넣는 형태("127.0.0.1", "[::1]").
    struct Address: Hashable {
        let host: String
        let port: Int
    }

    static func fetch() async throws -> UsageSnapshot {
        let candidates = findCandidates()
        guard !candidates.isEmpty else {
            throw UsageIssue.needsAction("Antigravity 앱을 켜면 Gemini 한도를 볼 수 있어요.")
        }
        let savedTokens = candidates.contains(where: { $0.csrf == nil }) ? daemonTokens() : [:]
        var tokenFound = false, portFound = false
        var statuses: [Int] = []
        var unreadable: UsageIssue?
        for candidate in candidates {
            guard let csrf = candidate.csrf ?? savedTokens[candidate.pid] else { continue }
            tokenFound = true
            let addresses = await listeningAddresses(pid: candidate.pid)
            portFound = portFound || !addresses.isEmpty
            // 2.34 이후는 실행 때 정한 HTTPS 포트에서 답한다는 보고가 있다. 예전 버전을 위해 HTTP도 묻는다
            for scheme in ["https", "http"] {
                for address in addresses {
                    guard let url = rpcURL(scheme, address, "RetrieveUserQuotaSummary"),
                          let response = try? await HTTP.send(url, method: "POST", headers: headers(csrf), json: requestBody,
                                                              session: HTTP.localSession)
                    else { continue }
                    guard response.status == 200 else {
                        statuses.append(response.status)
                        continue
                    }
                    do {
                        var snapshot = try GeminiQuotaParser.snapshot(fromAntigravitySummary: response.data, plan: nil)
                        snapshot.plan = await planName(scheme: scheme, address: address, csrf: csrf)
                        return snapshot
                    } catch let problem as UsageIssue {
                        // 다른 서버가 200으로 답했을 수도 있으니 나머지 포트도 묻는다
                        unreadable = unreadable ?? problem
                    }
                }
            }
        }
        throw unreadable ?? diagnose(tokenFound: tokenFound, portFound: portFound, statuses: statuses)
    }

    /// 어디서 막혔는지 화면에 알린다(토큰 값은 넣지 않는다).
    static func diagnose(tokenFound: Bool, portFound: Bool, statuses: [Int]) -> UsageIssue {
        if !tokenFound {
            return .failed("Antigravity는 켜져 있지만 접속 정보를 찾지 못했어요. Antigravity 업데이트로 방식이 바뀐 것 같아요.")
        }
        if !portFound { return .failed("Antigravity 한도 서버의 포트를 찾지 못했어요.") }
        if statuses.contains(401) || statuses.contains(403) {
            return .failed("Antigravity가 한도 요청을 거부했어요(접속 정보가 맞지 않아요).")
        }
        if statuses.contains(404) {
            return .failed("Antigravity가 한도 요청을 알아듣지 못했어요(HTTP 404). 업데이트로 요청 방식이 바뀐 것 같아요.")
        }
        // 400은 HTTPS 포트에 HTTP로 물었을 때 나오는 답이라 원인으로 보지 않는다
        if let status = statuses.first(where: { $0 != 400 }) {
            return .failed("Antigravity에서 한도 정보를 받지 못했어요(HTTP \(status)).")
        }
        return .failed("Antigravity 한도 서버에 연결하지 못했어요.")
    }

    // MARK: 요청

    private static var requestBody: [String: Any] {
        ["metadata": ["ideName": "antigravity", "extensionName": "antigravity", "locale": "en", "ideVersion": "unknown"]]
    }

    private static func headers(_ csrf: String) -> [String: String] {
        ["X-Codeium-Csrf-Token": csrf, "Connect-Protocol-Version": "1"]
    }

    private static func rpcURL(_ scheme: String, _ address: Address, _ method: String) -> URL? {
        URL(string: "\(scheme)://\(address.host):\(address.port)/exa.language_server_pb.LanguageServerService/\(method)")
    }

    private static func planName(scheme: String, address: Address, csrf: String) async -> String? {
        guard let url = rpcURL(scheme, address, "GetUserStatus"),
              let response = try? await HTTP.send(url, method: "POST", headers: headers(csrf), json: requestBody,
                                                  session: HTTP.localSession),
              response.status == 200, let root = JSON.object(response.data) else { return nil }
        return (((root["userStatus"] as? [String: Any])?["planStatus"] as? [String: Any])?["planInfo"] as? [String: Any])?["planName"] as? String
    }

    // MARK: 서버 찾기

    static func findCandidates() -> [Candidate] {
        languageServerPIDs().compactMap { pid in
            guard let process = ProcessArguments.read(pid: pid, environmentKeys: [tokenVariable]),
                  isAppServer(process.arguments) else { return nil }
            return Candidate(pid: pid, csrf: csrfToken(process))
        }
    }

    /// 앱이 띄운 서버만(IDE는 `--app_data_dir antigravity-ide`, CLI는 별도 폴더라 빠진다).
    static func isAppServer(_ arguments: [String]) -> Bool {
        guard let folder = option("--app_data_dir", in: arguments) else { return false }
        return folder == "antigravity" || folder.hasSuffix("/antigravity")
    }

    static func csrfToken(_ process: ProcessArguments) -> String? {
        nonEmpty(option("--csrf_token", in: process.arguments)) ?? nonEmpty(process.environment[tokenVariable])
    }

    /// `--name value` 또는 `--name=value`의 값. 값이 비었거나 다음 옵션이 오면 nil.
    static func option(_ name: String, in arguments: [String]) -> String? {
        for (index, argument) in arguments.enumerated() {
            let value: String?
            if argument == name {
                value = index + 1 < arguments.count ? arguments[index + 1] : nil
            } else if argument.hasPrefix(name + "=") {
                value = String(argument.dropFirst(name.count + 1))
            } else {
                continue
            }
            guard let value, !value.isEmpty, !value.hasPrefix("--") else { return nil }
            return value
        }
        return nil
    }

    /// 실행 파일 이름이 language_server로 시작하는 프로세스(language_server_macos_arm 등).
    private static func languageServerPIDs() -> [pid_t] {
        let estimate = proc_listallpids(nil, 0)
        guard estimate > 0 else { return [] }
        var pids = [pid_t](repeating: 0, count: Int(estimate) + 64)
        let count = pids.withUnsafeMutableBufferPointer {
            proc_listallpids($0.baseAddress, Int32($0.count * MemoryLayout<pid_t>.stride))
        }
        var buffer = [CChar](repeating: 0, count: Int(MAXPATHLEN))
        let capacity = UInt32(buffer.count)
        return pids.prefix(Int(max(count, 0))).filter { pid in
            guard pid > 0, proc_pidpath(pid, &buffer, capacity) > 0 else { return false }
            let path = String(decoding: buffer.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
            return (path as NSString).lastPathComponent.hasPrefix("language_server")
        }
    }

    private static func listeningAddresses(pid: pid_t) async -> [Address] {
        guard let lsof = try? await Command.run("/usr/sbin/lsof", ["-nP", "-iTCP", "-sTCP:LISTEN", "-a", "-p", String(pid)], timeout: 5)
        else { return [] }
        return listeningAddresses(lsofOutput: lsof.stdoutText)
    }

    /// lsof 출력의 TCP 대기 주소. 모든 주소(*)에서 기다리면 127.0.0.1로 묻고, 루프백이 아닌 주소는 뺀다.
    static func listeningAddresses(lsofOutput text: String) -> [Address] {
        var seen = Set<Address>()
        var addresses: [Address] = []
        for match in text.matches(of: /TCP (\S+):(\d+) \(LISTEN\)/) {
            guard let port = Int(match.2), (1...65535).contains(port) else { continue }
            let host: String
            switch match.1 {
            case "127.0.0.1", "*": host = "127.0.0.1"
            case "[::1]": host = "[::1]"
            default: continue
            }
            let address = Address(host: host, port: port)
            if seen.insert(address).inserted { addresses.append(address) }
        }
        return addresses.sorted { $0.port < $1.port }
    }

    /// `~/.gemini/antigravity/daemon/*.json`(Windows 2.38에서 보고: pid·httpsPort·httpPort·csrfToken).
    /// 이 맥에도 있는지는 확인하지 못해서, 실행 인자·환경 변수에서 토큰을 못 찾았을 때만 본다. 읽기만 한다.
    private static func daemonTokens() -> [pid_t: String] {
        let folder = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".gemini/antigravity/daemon")
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        var tokens: [pid_t: String] = [:]
        for file in files where file.pathExtension == "json" {
            guard let data = FileManager.default.contents(atPath: file.path), let entry = daemonToken(data) else { continue }
            tokens[entry.pid] = entry.csrf
        }
        return tokens
    }

    static func daemonToken(_ data: Data) -> (pid: pid_t, csrf: String)? {
        guard let root = JSON.object(data),
              let pid = JSON.double(root["pid"]).flatMap({ Int32(exactly: $0) }), pid > 0,
              let csrf = nonEmpty(root["csrfToken"] as? String) else { return nil }
        return (pid, csrf)
    }

    private static func nonEmpty(_ text: String?) -> String? {
        guard let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
        return text
    }
}

/// 다른 프로세스의 실행 인자와, 그중 골라낸 환경 변수(`sysctl KERN_PROCARGS2`).
/// 같은 사용자의 프로세스만 읽히고, 고르지 않은 환경 변수는 버린다.
struct ProcessArguments: Equatable {
    var arguments: [String]
    var environment: [String: String]

    static func read(pid: pid_t, environmentKeys: Set<String>) -> ProcessArguments? {
        var mib: [Int32] = [CTL_KERN, KERN_ARGMAX]
        var argmax: Int32 = 0
        var size = MemoryLayout<Int32>.size
        guard sysctl(&mib, 2, &argmax, &size, nil, 0) == 0, argmax > 0 else { return nil }
        var buffer = [UInt8](repeating: 0, count: Int(argmax))
        size = buffer.count
        mib = [CTL_KERN, KERN_PROCARGS2, pid]
        guard sysctl(&mib, 3, &buffer, &size, nil, 0) == 0 else { return nil }
        return parse(Array(buffer.prefix(size)), environmentKeys: environmentKeys)
    }

    /// argc(Int32) · 실행 파일 경로 · NUL 채움 · argv · envp · 빈 문자열 · (apple 문자열) 순서.
    static func parse(_ bytes: [UInt8], environmentKeys: Set<String>) -> ProcessArguments? {
        guard bytes.count > MemoryLayout<Int32>.size else { return nil }
        let argc = Int(bytes.withUnsafeBytes { $0.loadUnaligned(as: Int32.self) })
        guard argc >= 0 else { return nil }
        var index = MemoryLayout<Int32>.size
        while index < bytes.count, bytes[index] != 0 { index += 1 } // 실행 파일 경로
        while index < bytes.count, bytes[index] == 0 { index += 1 } // NUL 채움

        func next() -> String? {
            guard index < bytes.count else { return nil }
            let start = index
            while index < bytes.count, bytes[index] != 0 { index += 1 }
            defer { index += 1 }
            return String(decoding: bytes[start..<index], as: UTF8.self)
        }

        var arguments: [String] = []
        while arguments.count < argc, let argument = next() { arguments.append(argument) }
        guard arguments.count == argc else { return nil }
        var environment: [String: String] = [:]
        while let entry = next(), !entry.isEmpty {
            guard let equals = entry.firstIndex(of: "=") else { continue }
            let key = String(entry[..<equals])
            if environmentKeys.contains(key) { environment[key] = String(entry[entry.index(after: equals)...]) }
        }
        return ProcessArguments(arguments: arguments, environment: environment)
    }
}

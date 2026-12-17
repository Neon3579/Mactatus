import Foundation
import Testing
@testable import UsageKit

/// Antigravity language_server 찾기. 토큰·포트는 모두 지어낸 값이다.
@Suite("Antigravity 서버 찾기")
struct AntigravityDiscoveryTests {
    /// `sysctl(KERN_PROCARGS2)`가 돌려주는 모양: argc · 실행 파일 경로 · NUL 채움 · argv · envp · 빈 문자열 · apple 문자열.
    private func procargs(_ arguments: [String], environment: [String]) -> [UInt8] {
        let path = "/Applications/Antigravity.app/Contents/Resources/bin/language_server_macos_arm"
        var argc = Int32(arguments.count)
        var bytes = withUnsafeBytes(of: &argc) { Array($0) }
        bytes += Array(path.utf8) + [0, 0, 0, 0]
        for text in arguments + environment { bytes += Array(text.utf8) + [0] }
        bytes += [0]
        bytes += Array("executable_path=\(path)".utf8) + [0]
        return bytes
    }

    @Test func readsArgumentsAndOnlyRequestedEnvironment() throws {
        let arguments = ["language_server_macos_arm", "--standalone", "--subclient_type", "hub",
                         "--https_server_port", "0", "--app_data_dir", "antigravity"]
        let bytes = procargs(arguments, environment: ["HOME=/Users/me", "ANTIGRAVITY_SERVER_CSRF_TOKEN=env-token", "PATH=/usr/bin"])
        let process = try #require(ProcessArguments.parse(bytes, environmentKeys: [AntigravityQuota.tokenVariable]))
        #expect(process.arguments == arguments)
        #expect(process.environment == ["ANTIGRAVITY_SERVER_CSRF_TOKEN": "env-token"])
        #expect(AntigravityQuota.isAppServer(process.arguments))
        #expect(AntigravityQuota.csrfToken(process) == "env-token")
    }

    @Test func brokenBufferIsRejected() {
        #expect(ProcessArguments.parse([1, 0], environmentKeys: []) == nil)
        // argc가 실제 인자 수보다 크면 읽지 않는다
        var bytes = procargs(["a"], environment: [])
        bytes[0] = 9
        #expect(ProcessArguments.parse(bytes, environmentKeys: []) == nil)
    }

    @Test func tokenFromArgumentsOrEnvironment() {
        func token(_ arguments: [String], _ environment: [String: String] = [:]) -> String? {
            AntigravityQuota.csrfToken(ProcessArguments(arguments: arguments, environment: environment))
        }
        // 2.33까지: 실행 인자
        #expect(token(["ls", "--csrf_token", "arg-token", "--app_data_dir", "antigravity"]) == "arg-token")
        #expect(token(["ls", "--csrf_token=eq-token"]) == "eq-token")
        // 2.34부터: 환경 변수
        #expect(token(["ls", "--app_data_dir", "antigravity"], ["ANTIGRAVITY_SERVER_CSRF_TOKEN": "env-token"]) == "env-token")
        // 값 없는 옵션 뒤의 다른 옵션을 토큰으로 착각하지 않는다
        #expect(token(["ls", "--csrf_token", "--app_data_dir", "antigravity"]) == nil)
        #expect(token(["ls", "--csrf_token", ""], ["ANTIGRAVITY_SERVER_CSRF_TOKEN": " "]) == nil)
    }

    @Test func onlyTheDesktopAppServer() {
        #expect(AntigravityQuota.isAppServer(["ls", "--app_data_dir", "antigravity"]))
        #expect(AntigravityQuota.isAppServer(["ls", "--app_data_dir=antigravity"]))
        #expect(!AntigravityQuota.isAppServer(["ls", "--app_data_dir", "antigravity-ide"]))
        #expect(!AntigravityQuota.isAppServer(["ls", "--csrf_token", "x"]))
    }

    @Test func listeningAddressesFromLsof() {
        let output = """
        COMMAND     PID USER   FD   TYPE             DEVICE SIZE/OFF NODE NAME
        language_ 4242   me   12u  IPv4 0x1111111111111111      0t0  TCP 127.0.0.1:58653 (LISTEN)
        language_ 4242   me   13u  IPv6 0x2222222222222222      0t0  TCP [::1]:58654 (LISTEN)
        language_ 4242   me   14u  IPv4 0x3333333333333333      0t0  TCP *:58600 (LISTEN)
        language_ 4242   me   15u  IPv4 0x4444444444444444      0t0  TCP 127.0.0.1:58653 (LISTEN)
        language_ 4242   me   16u  IPv4 0x5555555555555555      0t0  TCP 192.168.0.10:58700 (LISTEN)
        """
        #expect(AntigravityQuota.listeningAddresses(lsofOutput: output) == [
            AntigravityQuota.Address(host: "127.0.0.1", port: 58600),
            AntigravityQuota.Address(host: "127.0.0.1", port: 58653),
            AntigravityQuota.Address(host: "[::1]", port: 58654),
        ])
    }

    @Test func daemonFileToken() throws {
        let data = Data(#"{"pid": 4242, "httpsPort": 58653, "httpPort": 58654, "lsVersion": "1.0", "csrfToken": "file-token"}"#.utf8)
        let entry = try #require(AntigravityQuota.daemonToken(data))
        #expect(entry.pid == 4242)
        #expect(entry.csrf == "file-token")
        #expect(AntigravityQuota.daemonToken(Data(#"{"pid": 4242}"#.utf8))?.csrf == nil)
    }

    @Test func issueSaysWhereItStopped() {
        #expect(AntigravityQuota.diagnose(tokenFound: false, portFound: false, statuses: []).message.contains("접속 정보를 찾지 못했어요"))
        #expect(AntigravityQuota.diagnose(tokenFound: true, portFound: false, statuses: []).message.contains("포트"))
        #expect(AntigravityQuota.diagnose(tokenFound: true, portFound: true, statuses: [400, 401]).message.contains("거부"))
        #expect(AntigravityQuota.diagnose(tokenFound: true, portFound: true, statuses: [400, 404]).message.contains("404"))
        #expect(AntigravityQuota.diagnose(tokenFound: true, portFound: true, statuses: [400]).message == "Antigravity 한도 서버에 연결하지 못했어요.")
    }
}

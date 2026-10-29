import AppKit
import Observation
import SwiftUI

/// 노치 허브: 내장 디스플레이의 노치 둘레에 검은 모양을 띄우고, 모듈 내용을 미니·펼침 상태로 보여준다.
///
/// - 창은 가장 큰 모양(펼침) 크기로 고정하고 안에서 모양만 바꾼다. 모양 밖은 투명하고, 마우스가 모양 위에 있을 때만
///   이벤트를 받는다(그 밖의 클릭은 아래 메뉴바로 그대로 간다).
/// - 전체 화면 Space로 바뀌면 시스템이 창을 화면 아래로 옮기므로 Space가 바뀔 때마다 위치를 다시 맞춘다(0단계 5번).
/// - 노치가 없는 화면만 있을 때(덮개를 닫고 외장 모니터만 쓸 때)는 쉰다. 외장 모니터에 가상 노치는 띄우지 않는다.
@MainActor
@Observable
public final class NotchController {
    public enum State: Sendable { case idle, compact, expanded }

    public private(set) var geometry: NotchGeometry?
    public private(set) var isExpanded = false
    /// 미니 표시를 잠깐 치운 상태. macOS 기본 « 를 누르면 숨은 아이콘들이 노치 왼쪽 메뉴바에 펼쳐지는데,
    /// 미니 날개가 그 자리를 덮으므로, 그 자리에 메뉴바 아이콘이 실제로 있는 동안은 비켜 준다
    public private(set) var isSteppingAside = false
    /// 화면 영역(CG 좌표)에 메뉴바 아이콘이 있는지 묻는다(앱이 손쉬운 사용으로 답한다)
    @ObservationIgnored public var hasMenuBarItem: ((CGRect) async -> Bool)?
    /// 펼친 화면에서 고른 탭(없으면 미니로 보이던 모듈)
    public var selectedModuleID: String?
    public var modules: [NotchModule] = []
    /// 펼친 화면의 톱니바퀴 버튼
    @ObservationIgnored public var onOpenSettings: (() -> Void)?
    /// 마우스를 올려 두면 펼치기까지 기다리는 시간
    @ObservationIgnored public var hoverDelay: Duration = .milliseconds(150)

    /// 미니 상태에서 노치 왼쪽으로 나오는 기본 폭
    static let wing: CGFloat = 72
    /// 미니 상태 왼쪽 날개의 최대 폭(창 크기를 정할 때 이만큼 여유를 둔다)
    static let maxWing: CGFloat = 220
    static let expandedSize = CGSize(width: 540, height: 178)
    static let topRadius: CGFloat = 6
    /// 창 가장자리 여유(그림자)
    static let margin: CGFloat = 24

    @ObservationIgnored private var panel: NotchPanel?
    @ObservationIgnored private var monitors: [Any] = []
    @ObservationIgnored private var observers: [NSObjectProtocol] = []
    @ObservationIgnored private var hoverTask: Task<Void, Never>?
    @ObservationIgnored private var collapseTask: Task<Void, Never>?
    @ObservationIgnored private var mouseInside = false
    @ObservationIgnored private var trackTask: Task<Void, Never>?
    /// 파일을 끌고 있는 중인지(끌기용 클립보드가 이번 누름 뒤에 바뀌었고 파일이 들어 있음)
    @ObservationIgnored private var fileDragActive = false
    @ObservationIgnored private var dragChangeCount = 0
    @ObservationIgnored private var watchTask: Task<Void, Never>?
    @ObservationIgnored private var lastCompactID: String?

    public init() {}

    public var state: State {
        if isExpanded { return .expanded }
        if isSteppingAside { return .idle }
        return compactModule != nil ? .compact : .idle
    }

    /// 미니 상태로 보여줄 모듈: 보여줄 것이 있는 모듈 중 우선순위가 가장 높은 것
    public var compactModule: NotchModule? {
        modules.filter { $0.compactPriority != nil }.max { ($0.compactPriority ?? 0) < ($1.compactPriority ?? 0) }
    }

    public var selectedModule: NotchModule? {
        modules.first { $0.id == selectedModuleID }
            ?? compactModule.flatMap { $0.showsTab ? $0 : nil }
            ?? modules.first { $0.showsTab }
    }

    /// 지금 상태의 모양 크기(위쪽 양 끝의 휘어짐 포함)
    var shapeSize: CGSize { size(for: state) }

    func size(for state: State) -> CGSize {
        guard let geometry else { return .zero }
        let notch = geometry.notch.size
        switch state {
        case .idle: return CGSize(width: notch.width + Self.topRadius * 2, height: notch.height)
        case .compact:
            // 미니 내용은 노치 왼쪽에만 둔다(오른쪽은 메뉴바 상태 아이콘이 바로 붙어 있어 가리지 않게)
            return CGSize(width: notch.width + compactWing + Self.topRadius * 2, height: notch.height)
        case .expanded: return CGSize(width: max(Self.expandedSize.width, notch.width + 200), height: Self.expandedSize.height)
        }
    }

    var compactWing: CGFloat { compactModule?.compactWingWidth ?? Self.wing }

    /// 모양을 노치 가운데에서 얼마나 옮길지: 미니 상태는 왼쪽 날개만 있으므로 그 절반만큼 왼쪽으로
    var shapeOffsetX: CGFloat { state == .compact ? -compactWing / 2 : 0 }

    /// 창 영역: 펼친 모양과, 왼쪽으로 가장 길게 나온 미니 모양을 모두 담을 만큼(노치 가운데 기준 양쪽 같은 폭)
    func panelFrame(_ geometry: NotchGeometry) -> CGRect {
        let expanded = size(for: .expanded)
        let compactSpan = geometry.notch.width + (Self.maxWing + Self.topRadius) * 2
        let largest = CGSize(width: max(expanded.width, compactSpan), height: expanded.height)
        return geometry.panelFrame(largest: largest, margin: Self.margin)
    }

    /// 지금 모양이 화면에서 차지하는 영역(Cocoa 좌표)
    func currentShapeFrame(_ geometry: NotchGeometry) -> CGRect {
        geometry.shapeFrame(shapeSize).offsetBy(dx: shapeOffsetX, dy: 0)
    }

    // MARK: - 켜기·끄기

    public func start() {
        guard panel == nil else { return }
        let panel = NotchPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.level = NSWindow.Level(rawValue: NSWindow.Level.mainMenu.rawValue + 3)
        panel.collectionBehavior = [.canJoinAllSpaces, .stationary, .fullScreenAuxiliary, .ignoresCycle]
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.ignoresMouseEvents = true
        panel.acceptsMouseMovedEvents = true
        let host = NSHostingView(rootView: NotchRootView(controller: self))
        host.autoresizingMask = [.width, .height]
        panel.contentView = host
        self.panel = panel
        reposition()
        observe()
        observeCompact()
    }

    public func stop() {
        monitors.forEach { NSEvent.removeMonitor($0) }
        monitors.removeAll()
        observers.forEach {
            NSWorkspace.shared.notificationCenter.removeObserver($0)
            NotificationCenter.default.removeObserver($0)
        }
        observers.removeAll()
        panel?.orderOut(nil)
        panel = nil
        isExpanded = false
    }

    // MARK: - 열고 닫기

    public func expand() {
        guard !isExpanded, geometry != nil else { return }
        collapseTask?.cancel()
        isExpanded = true
        panel?.ignoresMouseEvents = false
        NSHapticFeedbackManager.defaultPerformer.perform(.levelChange, performanceTime: .now)
    }

    public func collapse() {
        guard isExpanded else { return }
        isExpanded = false
        selectedModuleID = nil
        updateMouse()
    }

    public func select(_ module: NotchModule) {
        selectedModuleID = module.id
    }

    /// 스냅샷 확인용: 창 없이 정해진 노치 위치(기본값은 MacBook Air M2)와 상태로 그린 화면.
    public func previewView(expanded: Bool,
                            notch: CGRect = CGRect(x: 645.5, y: 924, width: 179, height: 32),
                            screen: CGRect = CGRect(x: 0, y: 0, width: 1470, height: 956)) -> some View {
        let geometry = NotchGeometry(notch: notch, screen: screen)
        self.geometry = geometry
        isExpanded = expanded
        let size = panelFrame(geometry).size
        return NotchRootView(controller: self).frame(width: size.width, height: size.height)
    }

    // MARK: - 위치

    private func reposition() {
        guard let panel else { return }
        guard let screen = NSScreen.screens.first(where: { $0.auxiliaryTopLeftArea != nil }),
              let geometry = NotchGeometry.make(screen: screen.frame, topLeft: screen.auxiliaryTopLeftArea,
                                                topRight: screen.auxiliaryTopRightArea) else {
            self.geometry = nil
            isExpanded = false
            panel.orderOut(nil)
            return
        }
        self.geometry = geometry
        let frame = panelFrame(geometry)
        if panel.frame != frame { panel.setFrame(frame, display: true) }
        panel.orderFrontRegardless()
    }

    private func observe() {
        let workspace = NSWorkspace.shared.notificationCenter
        // 전체 화면 Space로 바뀌면 시스템이 창을 아래로 옮긴다 → 바로, 그리고 전환 애니메이션 뒤에 한 번 더 맞춘다
        observers.append(workspace.addObserver(forName: NSWorkspace.activeSpaceDidChangeNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.reposition()
                Task { @MainActor [weak self] in
                    try? await Task.sleep(for: .milliseconds(600))
                    self?.reposition()
                }
            }
        })
        observers.append(NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.reposition() }
        })
        // 마우스 위치로 펼치기·접기와 클릭 통과를 정한다(다른 앱 위에서는 전역, 우리 창 위에서는 지역 감시)
        monitors.append(NSEvent.addGlobalMonitorForEvents(matching: [.mouseMoved, .leftMouseDragged]) { [weak self] _ in
            MainActor.assumeIsolated { self?.updateMouse() }
        } as Any)
        monitors.append(NSEvent.addLocalMonitorForEvents(matching: [.mouseMoved, .leftMouseDragged]) { [weak self] event in
            MainActor.assumeIsolated { self?.updateMouse() }
            return event
        } as Any)
        // 펼친 채로 다른 곳을 누르면 접는다. 누를 때마다 끌기용 클립보드 번호를 기억해, 이번 끌기가 파일인지 가린다
        monitors.append(NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.dragChangeCount = NSPasteboard(name: .drag).changeCount
                self.fileDragActive = false
                if self.isExpanded { self.collapse() }
                self.stepAsideIfNeeded()
            }
        } as Any)
        monitors.append(NSEvent.addGlobalMonitorForEvents(matching: .leftMouseUp) { [weak self] _ in
            MainActor.assumeIsolated { self?.fileDragActive = false }
        } as Any)
    }

    // MARK: - 마우스

    private func updateMouse() {
        guard let geometry, let panel else { return }
        let point = NSEvent.mouseLocation
        checkFileDrag()
        // 파일을 끌고 올 때는 노치 둘레를 조금 넓게 잡아 맞추기 쉽게 한다
        let shape = currentShapeFrame(geometry)
        let zone = fileDragActive && !isExpanded ? shape.insetBy(dx: -40, dy: -24) : shape
        let inside = zone.contains(point)
        panel.ignoresMouseEvents = !inside
        if inside, fileDragActive, let dropModule = modules.first(where: \.acceptsFileDrops) {
            // 파일을 끌고 다가오면 기다리지 않고 바로 트레이로 펼친다(그래야 그대로 놓을 수 있다)
            selectedModuleID = dropModule.id
            if !isExpanded { expand() }
        }
        guard inside != mouseInside else { return }
        mouseInside = inside
        if inside {
            startTracking()
            collapseTask?.cancel()
            guard !isExpanded else { return }
            let delay = hoverDelay
            hoverTask = Task { [weak self] in
                try? await Task.sleep(for: delay)
                guard !Task.isCancelled, let self, self.mouseInside else { return }
                self.expand()
            }
        } else {
            hoverTask?.cancel()
            guard isExpanded else { return }
            collapseTask = Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(300))
                guard !Task.isCancelled, let self, !self.mouseInside else { return }
                self.collapse()
            }
        }
    }

    /// 메뉴바를 누르면(« 열기·닫기 등) 잠깐 동안 미니 날개 자리에 메뉴바 아이콘이 생기는지 지켜본다.
    /// 아이콘이 있으면 비켜나고, 없어지면 곧바로 되돌린다. 클릭 횟수로 짐작하지 않고 실제 자리를 본다.
    private func stepAsideIfNeeded() {
        guard let geometry, hasMenuBarItem != nil, compactModule != nil || isSteppingAside else { return }
        let point = NSEvent.mouseLocation
        // 메뉴바 줄에서, 미니 날개 자리부터 오른쪽(« 와 상태 아이콘)을 누를 때만 본다(앱 메뉴를 누를 때는 보지 않음)
        let wingLeft = geometry.notch.minX - (compactModule?.compactWingWidth ?? Self.wing) - Self.topRadius
        guard point.y >= geometry.screen.maxY - geometry.notch.height - 2, point.x >= wingLeft else { return }
        watchObstruction()
    }

    /// 미니 표시가 새로 나타날 때(노래 시작·알림): 먼저 숨겨 둔 채 자리를 확인하고, 비어 있으면 보인다.
    /// « 줄이 열려 있으면 닫힐 때까지 비켜 있는다.
    private func observeCompact() {
        withObservationTracking {
            _ = self.compactModule?.id
        } onChange: { [weak self] in
            Task { @MainActor [weak self] in
                guard let self, self.panel != nil else { return }
                self.compactChanged()
                self.observeCompact()
            }
        }
    }

    private func compactChanged() {
        let id = compactModule?.id
        defer { lastCompactID = id }
        guard let id, id != lastCompactID, hasMenuBarItem != nil, !isExpanded else { return }
        isSteppingAside = true
        watchObstruction(for: 2)
    }

    /// - Parameter seconds: 아이콘이 없을 때 이만큼 지켜보고 그만둔다(비켜나 있으면 사라질 때까지, 최대 30초)
    private func watchObstruction(for seconds: TimeInterval = 6) {
        watchTask?.cancel()
        watchTask = Task { [weak self] in
            // 0.2초마다 미니 날개 자리에 메뉴바 아이콘이 있는지 본다
            let start = Date.now
            while !Task.isCancelled {
                guard let self, let check = self.hasMenuBarItem, let rect = self.compactWingRectCG() else { return }
                let blocked = await check(rect)
                guard !Task.isCancelled else { return }
                if blocked != self.isSteppingAside {
                    self.isSteppingAside = blocked
                    self.updateMouse()
                }
                let elapsed = Date.now.timeIntervalSince(start)
                if (!blocked && elapsed > seconds) || elapsed > 30 { break }
                try? await Task.sleep(for: .milliseconds(200))
            }
            if let self, self.isSteppingAside, Date.now.timeIntervalSince(start) > 30 {
                self.isSteppingAside = false
            }
        }
    }

    /// 미니 날개가 덮는 메뉴바 영역(CG 좌표: 왼쪽 위 원점, 노치 화면이 주 화면이라고 본다)
    private func compactWingRectCG() -> CGRect? {
        guard let geometry else { return nil }
        let wing = compactModule?.compactWingWidth ?? Self.wing
        return CGRect(x: geometry.notch.minX - wing - Self.topRadius, y: 0, width: wing + Self.topRadius, height: geometry.notch.height)
    }

    private func checkFileDrag() {
        guard !fileDragActive, NSEvent.pressedMouseButtons & 1 != 0 else { return }
        let pasteboard = NSPasteboard(name: .drag)
        guard pasteboard.changeCount != dragChangeCount else { return }
        fileDragActive = pasteboard.types?.contains(.fileURL) ?? false
    }

    /// 마우스가 모양 위에 있거나 펼쳐져 있는 동안 위치를 직접 확인한다.
    /// 노치 창은 키 창이 되지 않아서, 창 안(모양 밖의 투명한 곳, 예: 노치 옆 메뉴바 아이콘 위)에서 움직이면
    /// 이동 알림이 오지 않는다. 그러면 클릭 통과로 돌아가지 못해 그 아래 메뉴바 아이콘(서랍 ⌄ 등)을 누를 수 없었다.
    private func startTracking() {
        guard trackTask == nil else { return }
        trackTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(50))
                guard let self else { return }
                self.updateMouse()
                if !self.mouseInside && !self.isExpanded { break }
            }
            self?.trackTask = nil
        }
    }
}

/// 전체 화면 Space로 바뀔 때 시스템이 창을 화면 안쪽으로 옮기지 못하게 막는다.
final class NotchPanel: NSPanel {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
    /// 키 창이 되지 않는다: 펼쳐도 앞 앱의 키보드 입력을 가로채지 않게
    override var canBecomeKey: Bool { false }
}

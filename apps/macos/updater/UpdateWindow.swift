import AppKit

private final class UpdatePanel: NSWindow {
    override func cancelOperation(_ sender: Any?) { performClose(sender) }
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
           event.charactersIgnoringModifiers == "w" {
            performClose(nil)
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

@MainActor
final class UpdateWindow: NSObject, NSWindowDelegate {
    let host: NSRunningApplication
    let app: URL
    let current: String
    let currentBuild: Int?
    private let window = UpdatePanel(contentRect: NSRect(x: 0, y: 0, width: 468, height: 242),
                                  styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false)
    private let title = NSTextField(labelWithString: "")
    private let detail = NSTextField(wrappingLabelWithString: "")
    private let progress = NSProgressIndicator()
    private let channel = NSSegmentedControl(labels: Channel.allCases.map(\.title), trackingMode: .selectOne, target: nil, action: nil)
    private let amount = NSTextField(labelWithString: "")
    private let action = NSButton()
    private let cancel = NSButton()
    private let manual = NSButton()
    private var selected: Channel { Channel.allCases[channel.selectedSegment] }
    private var job: Task<Void, Never>?
    private var installing = false
    private var next: () -> Void = {}

    init(host: NSRunningApplication, app: URL, version: String, build: Int? = nil) throws {
        self.host = host
        self.app = app
        current = version
        currentBuild = build
        super.init()
        window.title = "Slowpage 软件更新"
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.backgroundColor = .textBackgroundColor
        window.isMovableByWindowBackground = true
        window.standardWindowButton(.zoomButton)?.isHidden = true
        window.standardWindowButton(.miniaturizeButton)?.isHidden = true
        let body = window.contentView!
        let mark = NSImageView(frame: NSRect(x: 28, y: 179, width: 22, height: 22))
        mark.image = NSImage(contentsOf: app.appendingPathComponent("Contents/Resources/SlowpageMark.svg"))
        mark.imageScaling = .scaleProportionallyUpOrDown
        let name = NSTextField(labelWithString: "slowpage")
        name.font = NSFont(name: "HelveticaNeue-Bold", size: 22)
        name.frame = NSRect(x: 55, y: 176, width: 140, height: 28)
        channel.selectedSegment = try Version(version).channel == .beta ? 1 : 0
        channel.setAccessibilityLabel("检查更新渠道")
        channel.controlSize = .large
        channel.segmentStyle = .rounded
        channel.selectedSegmentBezelColor = .labelColor
        channel.frame = NSRect(x: 294, y: 173, width: 146, height: 34)
        channel.target = self
        channel.action = #selector(refresh)
        let rule = NSBox(frame: NSRect(x: 28, y: 157, width: 412, height: 1))
        rule.boxType = .separator
        title.font = .systemFont(ofSize: 24, weight: .bold)
        title.frame = NSRect(x: 26, y: 104, width: 416, height: 34)
        detail.preferredMaxLayoutWidth = 412
        progress.frame = NSRect(x: 28, y: 61, width: 412, height: 10)
        progress.setAccessibilityLabel("更新进度")
        progress.controlSize = .small
        progress.maxValue = 1
        amount.font = .monospacedDigitSystemFont(ofSize: 13, weight: .medium)
        amount.alignment = .right
        amount.frame = NSRect(x: 370, y: 81, width: 72, height: 20)
        for button in [manual, action, cancel] {
            button.bezelStyle = .rounded
            button.target = self
        }
        manual.title = "版本说明"
        manual.image = NSImage(systemSymbolName: "arrow.up.right", accessibilityDescription: nil)
        manual.imagePosition = .imageRight
        manual.imageScaling = .scaleProportionallyDown
        manual.isBordered = false
        manual.contentTintColor = .secondaryLabelColor
        manual.action = #selector(openPage)
        manual.frame = NSRect(x: 20, y: 19, width: 82, height: 32)
        action.bezelColor = .labelColor
        action.controlSize = .large
        cancel.controlSize = .large
        action.action = #selector(proceed)
        action.keyEquivalent = "\r"
        action.frame = NSRect(x: 328, y: 18, width: 112, height: 32)
        cancel.keyEquivalent = "\u{1b}"
        cancel.action = #selector(close)
        let selector: NSView
        if #available(macOS 26.0, *), !NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency {
            action.bezelStyle = .glass
            cancel.bezelStyle = .glass
            let glass = NSGlassEffectView(frame: channel.frame)
            glass.cornerRadius = glass.bounds.height / 2
            channel.frame = glass.bounds.insetBy(dx: 3, dy: 3)
            channel.autoresizingMask = [.width, .height]
            let group = NSView(frame: glass.bounds)
            group.addSubview(channel)
            glass.contentView = group
            selector = glass
        } else {
            selector = channel
        }
        [mark, name, selector, rule, title, amount, progress].forEach { $0.autoresizingMask = [.minYMargin] }
        [mark, name, selector, rule, title, detail, amount, progress, manual, cancel, action].forEach { body.addSubview($0) }
    }
    func show() {
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
        refresh()
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool { !installing }
    func windowWillClose(_ notification: Notification) {
        next = {}
        job?.cancel()
        if job == nil { NSApp.terminate(nil) }
    }
    @objc private func close() { window.performClose(nil) }
    @objc private func proceed() { next() }
    @objc private func openPage() { NSWorkspace.shared.open(selected.page) }

    private func render(_ headline: String, _ text: String, _ button: String? = nil, dismissOnly: Bool = false, downloading: Bool = false, perform: @escaping () -> Void = {}) {
        title.stringValue = headline
        let lines = NSMutableParagraphStyle()
        lines.lineSpacing = 4
        detail.attributedStringValue = NSAttributedString(string: text, attributes: [
            .font: NSFont.systemFont(ofSize: 13), .foregroundColor: NSColor.secondaryLabelColor,
            .paragraphStyle: lines
        ])
        let busy = button == nil
        let height = max(20, ceil(detail.intrinsicContentSize.height))
        let extra = max(0, height - 38)
        let oldFrame = window.frame
        let newHeight = 242 + extra
        if newHeight != oldFrame.height {
            window.setFrame(NSRect(x: oldFrame.minX, y: oldFrame.maxY - newHeight,
                                   width: oldFrame.width, height: newHeight), display: false)
        }
        detail.frame = NSRect(x: 26, y: 101 - height + extra, width: busy ? 342 : 416, height: height)
        amount.isHidden = !downloading
        amount.stringValue = "0%"
        action.isHidden = busy
        action.title = button ?? ""
        action.isEnabled = !busy
        cancel.isHidden = installing || dismissOnly
        cancel.frame = NSRect(x: busy ? 350 : 226, y: 18, width: 90, height: 32)
        cancel.title = busy ? "取消" : "稍后"
        manual.isHidden = installing
        channel.isEnabled = button != nil
        cancel.isEnabled = !installing
        manual.isEnabled = !installing
        window.standardWindowButton(.closeButton)?.isEnabled = !installing
        progress.stopAnimation(nil)
        progress.isHidden = !busy
        progress.isIndeterminate = busy && !downloading
        progress.doubleValue = 0
        if progress.isIndeterminate { progress.startAnimation(nil) }
        next = perform
    }

    private func run(_ operation: @escaping () async throws -> Void) {
        job = Task { [self] in
            defer {
                job = nil
                if !window.isVisible { NSApp.terminate(nil) }
            }
            do { try await operation() }
            catch {
                installing = false
                if !Task.isCancelled {
                    render("更新未完成", error.localizedDescription, "重新检查") { [weak self] in self?.refresh() }
                }
            }
        }
    }

    @objc private func refresh() {
        let source = selected
        render("正在检查更新", "当前版本  \(current)")
        run { [self] in
            guard let candidate = try await check(source, current: current, currentBuild: currentBuild) else {
                render("暂无可用更新", "当前版本  \(current)", "完成", dismissOnly: true) { [weak self] in self?.close() }
                return
            }
            let size = ByteCountFormatter.string(fromByteCount: candidate.target.size, countStyle: .file)
            render("发现新版本", "\(candidate.version)  ·  \(size)\n当前版本  \(current)", "下载更新") { [weak self] in
                self?.prepare(candidate)
            }
        }
    }

    private func prepare(_ candidate: Release.Candidate) {
        let version = candidate.version
        let asset = candidate.target
        let targetBuild = candidate.targetBuild
        render("正在下载更新", "Slowpage \(version)", downloading: true)
        run { [self] in
            let parent = app.deletingLastPathComponent().resolvingSymlinksInPath()
            let locations = FileManager.default.urls(for: .applicationDirectory, in: [.userDomainMask, .localDomainMask])
            guard locations.contains(where: { $0.resolvingSymlinksInPath().path == parent.path }) else { throw Problem.location }
            let target = app, old = current, oldBuild = currentBuild
            let install = try await Task.detached {
                try Installation(app: target, current: old, currentBuild: oldBuild, version: version, targetBuild: targetBuild)
            }.value
            try Task.checkCancellation()
            let dmg = install.work.appendingPathComponent("Slowpage.dmg")
            try await download(asset.url, to: dmg, limit: asset.size) { [weak self] value in
                Task { @MainActor in
                    guard let self, !self.amount.isHidden else { return }
                    self.progress.doubleValue = max(value, self.progress.doubleValue)
                    self.amount.stringValue = "\(Int(100 * self.progress.doubleValue))%"
                }
            }
            render("正在验证安装包", "正在检查文件完整性、开发者签名和 Apple 公证。")
            try await Task.detached { try install.prepare(dmg: dmg, asset: asset) }.value
            try Task.checkCancellation()
            render("更新已就绪", "Slowpage \(version) 已通过验证。\n安装时将退出并重新打开 Slowpage。", "安装并重启") { [weak self] in self?.replace(install) }
        }
    }

    private func replace(_ install: Installation) {
        installing = true
        render("正在安装更新", "稍后将自动打开 Slowpage。")
        run { [self] in
            do {
                guard host.isTerminated || host.terminate() else { throw Problem.quit }
                for _ in 0..<150 where !host.isTerminated { try await Task.sleep(for: .milliseconds(100)) }
                guard host.isTerminated else { throw Problem.quit }
                try await install.install { url in try await self.launch(url) }
            } catch {
                if host.isTerminated, (try? verifyApp(app, version: current, expectedBuild: currentBuild)) != nil { try? await launch(app) }
                throw error
            }
            installing = false
            window.close()
        }
    }

    private func launch(_ url: URL) async throws {
        let config = NSWorkspace.OpenConfiguration()
        config.createsNewApplicationInstance = true
        let process = try await NSWorkspace.shared.openApplication(at: url, configuration: config)
        try await Task.sleep(for: .seconds(1))
        guard process.bundleURL?.standardizedFileURL.path == url.standardizedFileURL.path, !process.isTerminated else { throw Problem.reopen }
    }
}

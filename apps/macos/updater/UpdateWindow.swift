import AppKit

@MainActor
final class UpdateWindow: NSObject, NSWindowDelegate {
    let host: NSRunningApplication
    let app: URL
    let current: String
    private let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 440, height: 224),
                                  styleMask: [.titled, .closable], backing: .buffered, defer: false)
    private let title = NSTextField(labelWithString: "")
    private let detail = NSTextField(wrappingLabelWithString: "")
    private let progress = NSProgressIndicator()
    private let channel = NSPopUpButton()
    private let action = NSButton()
    private let cancel = NSButton()
    private let manual = NSButton()
    private var selected: Channel { Channel.allCases[channel.indexOfSelectedItem] }
    private var job: Task<Void, Never>?
    private var installing = false
    private var next: () -> Void = {}

    init(host: NSRunningApplication, app: URL, version: String) throws {
        self.host = host
        self.app = app
        current = version
        super.init()
        window.title = "Slowpage 软件更新"
        window.isReleasedWhenClosed = false
        window.delegate = self
        let body = window.contentView!
        let icon = NSImageView(frame: NSRect(x: 20, y: 141, width: 56, height: 56))
        icon.image = NSWorkspace.shared.icon(forFile: app.path)
        title.font = .systemFont(ofSize: 17, weight: .semibold)
        title.frame = NSRect(x: 90, y: 170, width: 315, height: 24)
        detail.textColor = .secondaryLabelColor
        detail.frame = NSRect(x: 90, y: 104, width: 316, height: 60)
        progress.frame = NSRect(x: 92, y: 91, width: 318, height: 10)
        progress.maxValue = 1
        channel.addItems(withTitles: Channel.allCases.map(\.title))
        channel.selectItem(at: try Version(version).channel == .beta ? 1 : 0)
        channel.frame = NSRect(x: 23, y: 22, width: 96, height: 30)
        channel.target = self
        channel.action = #selector(refresh)
        for button in [manual, action, cancel] {
            button.bezelStyle = .rounded
            button.target = self
        }
        manual.title = "发布页 ↗"
        manual.action = #selector(openPage)
        manual.frame = NSRect(x: 126, y: 22, width: 79, height: 30)
        action.action = #selector(proceed)
        action.keyEquivalent = "\r"
        action.frame = NSRect(x: 302, y: 22, width: 116, height: 30)
        cancel.title = "取消"
        cancel.keyEquivalent = "\u{1b}"
        cancel.action = #selector(close)
        cancel.frame = NSRect(x: 224, y: 22, width: 70, height: 30)
        [icon, title, detail, progress, channel, manual, action, cancel].forEach { body.addSubview($0) }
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

    private func render(_ headline: String, _ text: String, _ button: String? = nil, perform: @escaping () -> Void = {}) {
        title.stringValue = headline
        detail.stringValue = text
        action.title = button ?? "请稍候"
        action.isEnabled = button != nil
        channel.isEnabled = button != nil
        cancel.isEnabled = !installing
        manual.isEnabled = !installing
        window.standardWindowButton(.closeButton)?.isEnabled = !installing
        progress.isHidden = button != nil
        progress.isIndeterminate = true
        if button == nil { progress.startAnimation(nil) } else { progress.stopAnimation(nil) }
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
        render("正在检查更新…", "当前版本 \(current)  ·  \(source.title)")
        run { [self] in
            guard let (version, asset) = try await check(source, current: current) else {
                render("暂无可用更新", "当前版本 \(current)  ·  \(source.title)", "完成") { [weak self] in self?.close() }
                return
            }
            let size = ByteCountFormatter.string(fromByteCount: asset.size, countStyle: .file)
            render("发现新版本", "当前版本 \(current)\n可用版本 \(version)  ·  \(size)\n下载并验证后，你可以选择何时重启。", "下载更新") { [weak self] in
                self?.prepare(version, asset)
            }
        }
    }

    private func prepare(_ version: String, _ asset: Release.Target) {
        render("正在下载更新…", "Slowpage \(version)")
        progress.isIndeterminate = false
        progress.doubleValue = 0
        run { [self] in
            let parent = app.deletingLastPathComponent().resolvingSymlinksInPath()
            let locations = FileManager.default.urls(for: .applicationDirectory, in: [.userDomainMask, .localDomainMask])
            guard locations.contains(where: { $0.resolvingSymlinksInPath().path == parent.path }) else { throw Problem.location }
            let target = app, old = current
            let install = try await Task.detached { try Installation(app: target, current: old, version: version) }.value
            try Task.checkCancellation()
            let dmg = install.work.appendingPathComponent("Slowpage.dmg")
            try await download(asset.url, to: dmg, limit: asset.size) { [weak self] value in
                Task { @MainActor in
                    guard let self, !self.progress.isIndeterminate else { return }
                    self.progress.doubleValue = max(value, self.progress.doubleValue)
                    self.detail.stringValue = "Slowpage \(version)  ·  \(Int(100 * self.progress.doubleValue))%"
                }
            }
            render("正在验证安装包…", "正在检查文件完整性、开发者签名和 Apple 公证。")
            try await Task.detached { try install.prepare(dmg: dmg, asset: asset) }.value
            try Task.checkCancellation()
            render("更新已就绪", "Slowpage \(version) 已通过验证。\n安装时将退出并重新打开 Slowpage。", "安装并重启") { [weak self] in self?.replace(install) }
        }
    }

    private func replace(_ install: Installation) {
        installing = true
        render("正在安装更新…", "稍后将自动打开 Slowpage。")
        run { [self] in
            do {
                guard host.isTerminated || host.terminate() else { throw Problem.quit }
                for _ in 0..<150 where !host.isTerminated { try await Task.sleep(for: .milliseconds(100)) }
                guard host.isTerminated else { throw Problem.quit }
                try await install.install { url in try await self.launch(url) }
            } catch {
                if host.isTerminated, (try? verifyApp(app, version: current)) != nil { try? await launch(app) }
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

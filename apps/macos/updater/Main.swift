import AppKit

@main
struct UpdateMain {
    @MainActor static func main() {
        let application = NSApplication.shared
        application.setActivationPolicy(.accessory)
        let executable = URL(fileURLWithPath: CommandLine.arguments[0]).resolvingSymlinksInPath()
        let bundle = executable.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        guard let host = NSRunningApplication(processIdentifier: getppid()),
              host.bundleIdentifier == "app.slowpage.reader",
              host.bundleURL?.resolvingSymlinksInPath().path == bundle.path,
              host.executableURL?.resolvingSymlinksInPath().path == bundle.appendingPathComponent("Contents/MacOS/Slowpage").path else { return }
        let lock = open(bundle.path, O_RDONLY)
        guard lock >= 0, flock(lock, LOCK_EX | LOCK_NB) == 0 else {
            NSWorkspace.shared.runningApplications.first {
                $0.processIdentifier != getpid() && $0.executableURL?.resolvingSymlinksInPath().path == executable.path
            }?.activate()
            return
        }
        defer { close(lock) }
        do {
            let info = try appBundleInfo(bundle)
            let ui = try UpdateWindow(host: host, app: bundle, version: info.version, build: info.numericBuild)
            withExtendedLifetime(ui) {
                ui.show()
                application.run()
            }
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }
}

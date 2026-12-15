import CryptoKit
import Foundation

private let fm = FileManager.default
private let signature = #"anchor apple generic and certificate leaf[subject.OU] = "SK7DN68V4V" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and notarized"#

private func run(_ path: String, _ arguments: [String], failure: Problem) throws {
    let child = Process()
    child.executableURL = URL(fileURLWithPath: path)
    child.arguments = arguments
    child.standardInput = FileHandle.nullDevice
    child.standardOutput = FileHandle.nullDevice
    try child.run()
    child.waitUntilExit()
    guard child.terminationStatus == 0 else { throw failure }
}

func appVersion(_ app: URL) throws -> String {
    let plist = try Data(contentsOf: app.appendingPathComponent("Contents/Info.plist"))
    guard let info = try PropertyListSerialization.propertyList(from: plist, format: nil) as? [String: Any],
          info["CFBundleIdentifier"] as? String == "app.slowpage.reader",
          info["CFBundleExecutable"] as? String == "Slowpage",
          let version = info["CFBundleShortVersionString"] as? String else { throw Problem.application }
    return version
}

func verifyApp(_ app: URL, version: String) throws {
    guard try app.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink == false,
          try appVersion(app) == version else { throw Problem.application }
    try run("/usr/bin/codesign", ["--verify", "--deep", "--strict", "-R=" + signature +
        #" and identifier "app.slowpage.reader""#, app.path], failure: .application)
}

func verifyPackage(_ file: URL, asset: Release.Target) throws {
    guard try file.resourceValues(forKeys: [.fileSizeKey]).fileSize == Int(asset.size) else { throw Problem.package }
    let bytes = try Data(contentsOf: file, options: .mappedIfSafe)
    guard SHA256.hash(data: bytes).map({ String(format: "%02x", $0) }).joined() == asset.sha256
        else { throw Problem.package }
    try run("/usr/bin/codesign", ["--verify", "--strict", "-R=" + signature, file.path], failure: .package)
}

final class Installation {
    let app, work, staged: URL
    let current, version: String
    private var keepBackup = false
    init(app: URL, current: String, version: String) throws {
        guard try Version(current) < Version(version) else { throw Problem.catalog }
        self.app = app
        self.current = current
        self.version = version
        try verifyApp(app, version: current)
        guard fm.isWritableFile(atPath: app.deletingLastPathComponent().path) else { throw Problem.location }
        work = try fm.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: app, create: true)
        staged = work.appendingPathComponent("Slowpage.app")
    }

    deinit { if !keepBackup { try? fm.removeItem(at: work) } }

    func prepare(dmg: URL, asset: Release.Target) throws {
        try verifyPackage(dmg, asset: asset)
        let mount = work.appendingPathComponent("volume")
        try fm.createDirectory(at: mount, withIntermediateDirectories: false)
        try run("/usr/bin/hdiutil", ["attach", "-readonly", "-nobrowse", "-mountpoint", mount.path, dmg.path], failure: .package)
        defer {
            do { try run("/usr/bin/hdiutil", ["detach", mount.path], failure: .package) }
            catch { keepBackup = true }
        }
        let source = mount.appendingPathComponent("Slowpage.app")
        try verifyApp(source, version: version)
        try run("/usr/bin/ditto", [source.path, staged.path], failure: .location)
        try verifyApp(staged, version: version)
    }

    // Same-volume exchange keeps the old bundle available until the new app launches.
    private func swap() throws {
        guard renamex_np(staged.path, app.path, UInt32(RENAME_SWAP)) == 0 else { throw Problem.location }
    }

    func install(launch: (URL) async throws -> Void) async throws {
        try verifyApp(app, version: current)
        try verifyApp(staged, version: version)
        try swap()
        do {
            try verifyApp(app, version: version)
            try await launch(app)
        } catch {
            do { try swap() } catch {
                keepBackup = true
                throw Problem.restore(staged.path)
            }
            throw Problem.reopen
        }
    }
}

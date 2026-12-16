import Foundation

@main
struct UpdateTests {
    static func main() throws {
        let stable = "0.1.0", beta = "0.1.0-beta.20261215.56"
        let versions = ["0.0.9", "0.1.0-beta.20261214.99", "0.1.0-beta.20261215.9", beta, stable, "0.1.1-beta.20261215.1", "0.10.0"]
        let ordered = try versions.map(Version.init)
        precondition(ordered.reversed().sorted() == ordered)
        for bad in ["v0.1.0", "0.01.0", "0.1.0-beta.123.1", "0.1.0-beta.-1.1", "0.1.0+build", "1.0"] {
            precondition((try? Version(bad)) == nil)
        }
        let hash = String(repeating: "a", count: 64)
        func catalog(_ version: String, _ channel: Channel) -> String {
            let tag = channel == .stable ? "v\(version)" : "beta"
            return """
            {"schema_version":1,"product":"slowpage","installation":"manual-dmg",
            "version":"\(version)","channel":"\(channel.rawValue)","tag":"\(tag)",
            "targets":{"aarch64-apple-darwin":{"sha256":"\(hash)","signed":true,"notarized":true,
            "size":42,"url":"\(Channel.base)/download/\(tag)/Slowpage-\(version).dmg"}}}
            """
        }
        let json = catalog(stable, .stable)
        let candidate = try Release.candidate(Data(json.utf8), current: beta, channel: .stable)
        precondition(candidate?.0 == stable)
        let same = try Release.candidate(Data(json.utf8), current: stable, channel: .stable)
        precondition(same == nil)
        let preview = Data(catalog(beta, .beta).utf8)
        let newer = try Release.candidate(preview, current: versions[2], channel: .beta)
        precondition(newer?.0 == beta)
        let older = try Release.candidate(preview, current: stable, channel: .beta)
        precondition(older == nil)
        for (old, bad) in [("github.com", "example.org"), ("stable", "beta"), ("v0.1.0", "latest"),
                           ("42", "0"), ("aarch64", "x86_64"), (hash, "bad"), ("true", "false"),
                           ("slowpage", "other"), ("manual-dmg", "other")] {
            let changed = json.replacingOccurrences(of: old, with: bad)
            do {
                _ = try Release.candidate(Data(changed.utf8), current: beta, channel: .stable)
                fatalError("accepted unexpected field \(old)")
            } catch Problem.catalog {}
        }
        print("Update version and channel checks passed")
    }
}

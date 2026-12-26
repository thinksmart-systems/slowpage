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
        let sha = String(repeating: "b", count: 40)
        func catalog(_ version: String, _ channel: Channel, targetSha: String? = nil, promotedFrom: String? = nil) -> String {
            let tag = channel == .stable ? "v\(version)" : "beta"
            var extra = ""
            if let targetSha { extra += ",\"target_sha\":\"\(targetSha)\"" }
            if let promotedFrom { extra += ",\"promoted_from\":\"\(promotedFrom)\"" }
            return """
            {"schema_version":1,"product":"slowpage","installation":"manual-dmg",
            "version":"\(version)","channel":"\(channel.rawValue)","tag":"\(tag)"\(extra),
            "targets":{"aarch64-apple-darwin":{"sha256":"\(hash)","signed":true,"notarized":true,
            "size":42,"url":"\(Channel.base)/download/\(tag)/Slowpage-\(version).dmg"}}}
            """
        }
        let json = catalog(stable, .stable)
        let candidate = try Release.candidate(Data(json.utf8), current: beta, channel: .stable)
        precondition(candidate?.version == stable)
        let same = try Release.candidate(Data(json.utf8), current: stable, channel: .stable)
        precondition(same == nil)
        let preview = Data(catalog(beta, .beta).utf8)
        let newer = try Release.candidate(preview, current: versions[2], channel: .beta)
        precondition(newer?.version == beta && newer?.targetBuild == 56)
        let older = try Release.candidate(preview, current: stable, channel: .beta)
        precondition(older == nil)

        // Stable v0.1.5 (both deployed v0.1.5 without build and with build) -> promoted Stable v0.1.6.
        let promotedBeta145 = "0.1.6-beta.20261227.145"
        let promotedStableJson = Data(catalog("0.1.6", .stable, targetSha: sha, promotedFrom: promotedBeta145).utf8)
        let fromV015Deployed = try Release.candidate(promotedStableJson, current: "0.1.5", channel: .stable)
        precondition(fromV015Deployed?.version == "0.1.6" && fromV015Deployed?.targetBuild == 145)
        let fromV015WithBuild = try Release.candidate(promotedStableJson, current: "0.1.5", currentBuild: 13, channel: .stable)
        precondition(fromV015WithBuild?.version == "0.1.6" && fromV015WithBuild?.targetBuild == 145)

        // Legacy beta -> promoted Stable v0.1.6.
        let fromLegacyBeta = try Release.candidate(promotedStableJson, current: "0.1.6-beta.20261220.30", currentBuild: 14, channel: .stable)
        precondition(fromLegacyBeta?.version == "0.1.6" && fromLegacyBeta?.targetBuild == 145)

        // Channel-neutral beta (0.1.6, build 144) -> newer beta (0.1.6-beta.20261227.145).
        let beta145Json = Data(catalog(promotedBeta145, .beta, targetSha: sha).utf8)
        let neutralToNewerBeta = try Release.candidate(beta145Json, current: "0.1.6", currentBuild: 144, channel: .beta)
        precondition(neutralToNewerBeta?.version == promotedBeta145 && neutralToNewerBeta?.targetBuild == 145)
        // Same build (145 -> 145) or older build (146 -> 145) is NOT offered.
        let sameBetaBuild = try Release.candidate(beta145Json, current: "0.1.6", currentBuild: 145, channel: .beta)
        precondition(sameBetaBuild == nil)
        let olderBetaBuild = try Release.candidate(beta145Json, current: "0.1.6", currentBuild: 146, channel: .beta)
        precondition(olderBetaBuild == nil)
        // Newer base version (0.1.7, build 10) never downgrades to 0.1.6-beta.*.145.
        let newerBase = try Release.candidate(beta145Json, current: "0.1.7", currentBuild: 10, channel: .beta)
        precondition(newerBase == nil)

        // Channel-neutral beta (0.1.6, build 144) -> promoted Stable v0.1.6 (promoted from build 145).
        let neutralBetaToPromotedStable = try Release.candidate(promotedStableJson, current: "0.1.6", currentBuild: 144, channel: .stable)
        precondition(neutralBetaToPromotedStable?.version == "0.1.6" && neutralBetaToPromotedStable?.targetBuild == 145)
        // Channel-neutral beta (0.1.6, build 145) -> promoted Stable v0.1.6 from exact same build 145 -> already up to date.
        let samePromotedBuild = try Release.candidate(promotedStableJson, current: "0.1.6", currentBuild: 145, channel: .stable)
        precondition(samePromotedBuild == nil)

        for (old, bad) in [("github.com", "example.org"), ("stable", "beta"), ("v0.1.0", "latest"),
                           ("42", "0"), ("aarch64", "x86_64"), (hash, "bad"), ("true", "false"),
                           ("slowpage", "other"), ("manual-dmg", "other")] {
            let changed = json.replacingOccurrences(of: old, with: bad)
            do {
                _ = try Release.candidate(Data(changed.utf8), current: beta, channel: .stable)
                fatalError("accepted unexpected field \(old)")
            } catch Problem.catalog {}
        }

        // Reject malformed optional provenance fields.
        for badCatalog in [
            catalog("0.1.6", .stable, targetSha: "not-a-sha"),
            catalog("0.1.6", .stable, targetSha: sha, promotedFrom: "0.1.5-beta.20261227.145"),
            catalog("0.1.6", .stable, targetSha: sha, promotedFrom: "0.1.6"),
            catalog(promotedBeta145, .beta, targetSha: sha, promotedFrom: "0.1.6-beta.20261226.144"),
        ] {
            do {
                _ = try Release.candidate(Data(badCatalog.utf8), current: "0.1.5", channel: badCatalog.contains("\"channel\":\"beta\"") ? .beta : .stable)
                fatalError("accepted invalid provenance catalog: \(badCatalog)")
            } catch Problem.catalog {}
        }

        // Verify Info.plist metadata validation for channel-neutral beta, legacy beta, and stable bundles.
        let fm = FileManager.default
        let work = fm.temporaryDirectory.appendingPathComponent("slowpage-updater-test-\(UUID().uuidString)")
        try fm.createDirectory(at: work, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: work) }

        func makeApp(_ name: String, shortVersion: String, build: String?) throws -> URL {
            let app = work.appendingPathComponent(name)
            let contents = app.appendingPathComponent("Contents")
            try fm.createDirectory(at: contents, withIntermediateDirectories: true)
            var dict: [String: Any] = [
                "CFBundleIdentifier": "app.slowpage.reader",
                "CFBundleExecutable": "Slowpage",
                "CFBundleShortVersionString": shortVersion,
            ]
            if let build { dict["CFBundleVersion"] = build }
            let plist = try PropertyListSerialization.data(fromPropertyList: dict, format: .xml, options: 0)
            try plist.write(to: contents.appendingPathComponent("Info.plist"))
            return app
        }

        func expectApplicationFailure(_ block: () throws -> Void, _ message: String) {
            do {
                try block()
                fatalError("expected Problem.application: \(message)")
            } catch Problem.application {} catch {
                fatalError("unexpected error for \(message): \(error)")
            }
        }

        let neutralBetaApp = try makeApp("NeutralBeta.app", shortVersion: "0.1.6", build: "145")
        let wrongBuildApp = try makeApp("WrongBuild.app", shortVersion: "0.1.6", build: "144")
        let missingBuildApp = try makeApp("MissingBuild.app", shortVersion: "0.1.6", build: nil)
        let legacyBetaApp = try makeApp("LegacyBeta.app", shortVersion: promotedBeta145, build: "14")

        let neutralShort = try appVersion(neutralBetaApp)
        let neutralInfo = try appBundleInfo(neutralBetaApp)
        precondition(neutralShort == "0.1.6")
        precondition(neutralInfo.numericBuild == 145)

        // Channel-neutral bundle satisfies BOTH beta (0.1.6-beta.20261227.145) AND promoted stable (0.1.6, build 145).
        try verifyAppBundleMetadata(neutralBetaApp, version: promotedBeta145)
        try verifyAppBundleMetadata(neutralBetaApp, version: "0.1.6")
        try verifyAppBundleMetadata(neutralBetaApp, version: "0.1.6", expectedBuild: 145)

        // Legacy beta bundle still verifies for beta, but is strictly rejected for stable.
        try verifyAppBundleMetadata(legacyBetaApp, version: promotedBeta145)
        expectApplicationFailure({ try verifyAppBundleMetadata(legacyBetaApp, version: "0.1.6") }, "legacy beta accepted as stable")

        // Wrong or missing CFBundleVersion is rejected for channel-neutral beta and promoted stable.
        expectApplicationFailure({ try verifyAppBundleMetadata(wrongBuildApp, version: promotedBeta145) }, "wrong build accepted for channel-neutral beta")
        expectApplicationFailure({ try verifyAppBundleMetadata(missingBuildApp, version: promotedBeta145) }, "missing build accepted for channel-neutral beta")
        expectApplicationFailure({ try verifyAppBundleMetadata(wrongBuildApp, version: "0.1.6", expectedBuild: 145) }, "wrong build accepted for promoted stable")
        expectApplicationFailure({ try verifyAppBundleMetadata(neutralBetaApp, version: "0.1.5") }, "0.1.6 accepted as 0.1.5")

        print("Update version, bundle metadata, and channel checks passed")
    }
}

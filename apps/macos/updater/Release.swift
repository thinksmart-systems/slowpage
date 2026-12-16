import Foundation

enum Problem: Error, LocalizedError {
    case catalog, package, application, location, busy, quit, reopen, restore(String)
    var errorDescription: String? {
        switch self {
        case .catalog: return "无法验证这个通道的版本信息。请稍后重试。"
        case .package: return "安装包不完整或签名无效。请重新下载。"
        case .application: return "无法确认应用的版本、开发者签名或公证。"
        case .location: return "请将 Slowpage 移至可写的「应用程序」文件夹，或手动安装。"
        case .busy: return "另一个更新正在进行中。"
        case .quit: return "Slowpage 仍在运行。请保存工作后重试。"
        case .reopen: return "新版未能启动，已恢复原版。"
        case .restore(let path): return "无法自动恢复。原版保留在 \(path)。"
        }
    }
}

enum Channel: String, CaseIterable {
    case stable, beta
    var title: String { self == .beta ? "Beta 版" : "正式版" }
    static let base = "https://github.com/thinksmart-systems/slowpage/releases"
    var catalog: URL {
        let path = self == .beta ? "download/beta" : "latest/download"
        return URL(string: "\(Self.base)/\(path)/distribution.json")!
    }
    var page: URL { URL(string: Self.base + (self == .beta ? "/tag/beta" : "/latest"))! }
}

struct Version: Comparable {
    let parts: [Int]
    let channel: Channel
    init(_ value: String) throws {
        let fields = value.components(separatedBy: "-beta.")
        let base = fields[0].components(separatedBy: ".")
        let suffix = fields.count == 2 ? fields[1].components(separatedBy: ".") : []
        guard base.count == 3, fields.count == 1 || (fields.count == 2 && suffix.count == 2 && suffix[0].count == 8) else {
            throw Problem.catalog
        }
        let numbers = try (base + suffix).map { part -> Int in
            guard let n = Int(part), n >= 0, String(n) == part else { throw Problem.catalog }
            return n
        }
        channel = suffix.isEmpty ? .stable : .beta
        parts = Array(numbers.prefix(3)) + [suffix.isEmpty ? 1 : 0] + numbers.dropFirst(3)
    }
    static func < (lhs: Self, rhs: Self) -> Bool { lhs.parts.lexicographicallyPrecedes(rhs.parts) }
}

struct Release: Decodable {
    let schema_version: Int
    let product, channel, version, tag, installation: String
    struct Target: Decodable {
        let url: URL
        let sha256: String
        let size: Int64
        let signed, notarized: Bool
    }
    let targets: [String: Target]

    static func candidate(_ data: Data, current: String, channel: Channel) throws -> (String, Target)? {
        guard data.count <= 65536, let release = try? JSONDecoder().decode(Self.self, from: data),
              release.schema_version == 1, release.product == "slowpage",
              release.installation == "manual-dmg", release.channel == channel.rawValue,
              try Version(release.version).channel == channel,
              release.tag == (channel == .beta ? "beta" : "v" + release.version),
              let asset = release.targets["aarch64-apple-darwin"], asset.signed, asset.notarized,
              (1...536870912).contains(asset.size), asset.sha256.utf8.count == 64,
              asset.sha256.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }),
              asset.url.absoluteString == "\(Channel.base)/download/\(release.tag)/Slowpage-\(release.version).dmg"
        else { throw Problem.catalog }
        guard try Version(current) < Version(release.version) else { return nil }
        return (release.version, asset)
    }
}

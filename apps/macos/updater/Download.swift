import Foundation

private final class Transfer: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    // URLSession invokes these callbacks serially on its delegate queue.
    let destination: URL
    let response = AsyncThrowingStream<Void, Error>.makeStream()
    private var failure: Error? = Problem.package
    let limit: Int64
    let report: @Sendable (Double) -> Void
    init(destination: URL, limit: Int64, report: @escaping @Sendable (Double) -> Void) {
        self.destination = destination
        self.limit = limit
        self.report = report
    }

    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        let url = request.url
        let host = url?.host ?? ""
        let allowed = host == "github.com" || host == "release-assets.githubusercontent.com" || host == "objects.githubusercontent.com"
        completionHandler(allowed && url?.scheme == "https" ? request : nil)
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
                    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        if totalBytesWritten > limit { downloadTask.cancel() }
        else { report(Double(totalBytesWritten) / Double(limit)) }
    }
}

extension Transfer: URLSessionDownloadDelegate {
    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        do {
            guard (downloadTask.response as? HTTPURLResponse)?.statusCode == 200,
                  try location.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? Int.max <= Int(limit)
            else { throw Problem.catalog }
            try FileManager.default.moveItem(at: location, to: destination)
            failure = nil
        } catch { failure = error }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        let continuation = response.continuation
        if let error { continuation.finish(throwing: error) }
        else { continuation.finish(throwing: failure) }
    }
}

func download(_ url: URL, to file: URL, limit: Int64, report: @escaping @Sendable (Double) -> Void) async throws {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.timeoutIntervalForRequest = 30
    configuration.timeoutIntervalForResource = 600
    let transfer = Transfer(destination: file, limit: limit, report: report)
    let session = URLSession(configuration: configuration, delegate: transfer, delegateQueue: nil)
    defer { session.invalidateAndCancel() }
    let request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
    try Task.checkCancellation()
    session.downloadTask(with: request).resume()
    for try await _ in transfer.response.stream {}
    try Task.checkCancellation()
}

func check(_ channel: Channel, current: String, currentBuild: Int? = nil) async throws -> Release.Candidate? {
    let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: file) }
    try await download(channel.catalog, to: file, limit: 65536) { _ in }
    return try Release.candidate(Data(contentsOf: file), current: current, currentBuild: currentBuild, channel: channel)
}

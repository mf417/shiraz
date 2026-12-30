// SPDX-License-Identifier: GPL-3.0-only
import Foundation

/// The launcher uses the Rust tools built in the selected checkout.
public struct RuntimeLocation: Equatable, Sendable {
    public let root: URL
    public var cli: URL { root.appending(path: "build/bin/shiraz-cli") }

    public init(root: URL) {
        self.root = root
    }

    public struct Invalid: Error, LocalizedError, Sendable {
        public var message: String
        public var errorDescription: String? { message }
    }

    /// Throws when `root` does not look like a Shiraz checkout.
    public static func validate(root: URL, fileManager: FileManager = .default) throws {
        var isDirectory: ObjCBool = false
        guard fileManager.fileExists(atPath: root.path, isDirectory: &isDirectory), isDirectory.boolValue else {
            throw Invalid(message: "\(root.path) is not a folder.")
        }
        for marker in ["VERSION", "rust/Cargo.toml"]
            where !fileManager.fileExists(atPath: root.appending(path: marker).path) {
            throw Invalid(message: "\(root.path) is not a Shiraz checkout (missing \(marker)).")
        }
    }

    public static func version(root: URL) -> String? {
        (try? String(contentsOf: root.appending(path: "VERSION"), encoding: .utf8))?
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Environment variable first, then walk up from the app or current
    /// directory. This finds the checkout for `swift run` and for a bundle
    /// built under the checkout's `build/` directory.
    public static func detectRoot(
        environment: [String: String] = ProcessInfo.processInfo.environment,
        executable: URL? = Bundle.main.executableURL,
        currentDirectory: URL = URL(fileURLWithPath: FileManager.default.currentDirectoryPath),
        fileManager: FileManager = .default
    ) -> URL? {
        var candidates: [URL] = []
        if let path = environment["SHIRAZ_ROOT"], !path.isEmpty {
            candidates.append(URL(fileURLWithPath: path))
        }
        for start in [executable?.deletingLastPathComponent(), currentDirectory].compactMap({ $0 }) {
            var directory = start.standardizedFileURL
            for _ in 0 ..< 12 {
                candidates.append(directory)
                let parent = directory.deletingLastPathComponent()
                if parent == directory { break }
                directory = parent
            }
        }
        return candidates.first { (try? validate(root: $0, fileManager: fileManager)) != nil }
    }

    public var environment: [String: String] {
        var env = ProcessInfo.processInfo.environment
        env["SHIRAZ_HOME"] = root.path
        return env
    }
}

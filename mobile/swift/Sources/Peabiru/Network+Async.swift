// The calls of a network as async functions: computed off the threads of the
// caller's task, and stopped when that task is cancelled.

import Foundation

extension Network {
    /// Open the file of a network that was saved to be used in place. See
    /// `open(path:)`.
    public static func open(_ file: URL) throws -> Network {
        try open(path: file.path)
    }

    /// Check the whole file of a saved network. It is worth doing once after
    /// a file is downloaded or copied: the calls on a damaged one may fail or
    /// give wrong answers.
    ///
    /// It reads all of the file, some seconds for that of a large country, in
    /// little memory. Throws `PeabiruError.DamagedFile` with what is wrong, or
    /// `UnusableFile` when the damage is such that it does not open. A task
    /// cancelled meanwhile gets its `CancellationError` when the reading
    /// ends.
    ///
    /// This finds damage. It cannot tell a file made up on purpose, whose
    /// numbers agree with each other and with its checksum, and the routes of
    /// such a file may be wrong. If your app downloads networks, publish a
    /// cryptographic hash of each (such as SHA-256) or sign it, and check that
    /// in the app.
    public static func verify(path: String) async throws {
        try await compute { try verifyNetwork(path: path, cancel: $0) }
    }

    /// The fastest way by car from a point to another, with what the driver
    /// is told.
    ///
    /// Each point meets the nearest street a car may use, within 1,600 m. An
    /// origin at a junction may be left by any street there.
    /// A destination on a one-way street that no trip gets to by that street
    /// meets the nearest street with two ways instead.
    /// With the bearing of a car that moves the origin meets the street that
    /// suits its place and its bearing best, and the route sets off that way.
    ///
    /// Throws `PeabiruError` when there is no route, and `CancellationError`
    /// when the task is cancelled.
    public func route(
        from origin: Coordinate,
        to destination: Coordinate,
        bearing: Bearing? = nil,
        options: RouteOptions = RouteOptions()
    ) async throws -> Route {
        try await compute { cancel in
            try self.route(
                from: origin, to: destination, bearing: bearing, options: options, cancel: cancel)
        }
    }

    /// The streets that a car followed, from the points of its trace, in the
    /// order they were passed by: at most 10,000, and 5,000 km. Cut a longer
    /// trace and match its parts.
    ///
    /// Throws `PeabiruError`, and `CancellationError` when the task is
    /// cancelled.
    public func matchTrace(
        points: [Coordinate],
        options: MatchOptions = MatchOptions()
    ) async throws -> MatchedTrace {
        try await compute { cancel in
            try self.matchTrace(points: points, options: options, cancel: cancel)
        }
    }
}

/// Where the calls are computed: as many at a time as there are cores, so
/// that the memory they take together is bounded too. They do not run on the
/// threads that Swift keeps for its tasks, which are few and must not be held.
private let queue: OperationQueue = {
    let queue = OperationQueue()
    queue.name = "Peabiru"
    queue.qualityOfService = .userInitiated
    queue.maxConcurrentOperationCount = ProcessInfo.processInfo.activeProcessorCount
    return queue
}()

/// Do some work off the task that asks for it, with a token that is cancelled
/// with the task.
private func compute<T: Sendable>(
    _ work: @escaping @Sendable (CancelToken) throws -> T
) async throws -> T {
    let cancel = CancelToken()
    return try await withTaskCancellationHandler {
        try await withCheckedThrowingContinuation { continuation in
            queue.addOperation {
                do {
                    continuation.resume(returning: try work(cancel))
                } catch PeabiruError.Cancelled {
                    continuation.resume(throwing: CancellationError())
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    } onCancel: {
        cancel.cancel()
    }
}

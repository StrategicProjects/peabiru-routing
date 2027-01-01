import Foundation

extension PeabiruError: LocalizedError {
    /// What went wrong, for the developer, in English.
    public var message: String {
        switch self {
        case .UnusableFile(let message), .DamagedFile(let message), .NoCarHierarchy(let message),
            .NoStreetNames(let message), .NoRoadFeatures(let message), .InvalidInput(let message),
            .TraceTooLong(let message), .NoStreetNear(let message, _), .NoRoute(let message),
            .Cancelled(let message), .InternalFailure(let message):
            return message
        }
    }

    public var errorDescription: String? { message }
}

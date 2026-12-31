// To and from the types of Core Location, for those who use them. The rest of
// the package does not need it.

#if canImport(CoreLocation)
import CoreLocation

extension Coordinate {
    public init(_ coordinate: CLLocationCoordinate2D) {
        self.init(latitude: coordinate.latitude, longitude: coordinate.longitude)
    }
}

extension CLLocationCoordinate2D {
    public init(_ coordinate: Coordinate) {
        self.init(latitude: coordinate.latitude, longitude: coordinate.longitude)
    }
}

extension Bearing {
    /// The bearing of a car from a position of the system: its course, and
    /// the accuracy of its place. `nil` when the course is not known, as for
    /// a car that is standing.
    public init?(_ location: CLLocation) {
        guard location.course >= 0 else { return nil }
        // a negative accuracy is that of a place that is not known
        let accuracy = location.horizontalAccuracy
        guard accuracy >= 0 else { return nil }
        self.init(degrees: location.course, accuracy: min(max(accuracy, 1), 1000))
    }
}
#endif

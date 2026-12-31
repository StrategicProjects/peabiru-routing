import Foundation
import Peabiru

/// The network of the bundle, and the route between the two last taps.
@MainActor
final class Navigator: ObservableObject {
    @Published private(set) var origin: StreetPosition?
    @Published private(set) var destination: StreetPosition?
    @Published private(set) var route: Route?
    @Published private(set) var message = "Tap a street to start from."

    let bounds: Bounds?
    private let network: Network?
    private var task: Task<Void, Never>?

    init() {
        do {
            guard let file = Bundle.main.url(forResource: "sao-paulo", withExtension: "network")
            else { throw CocoaError(.fileNoSuchFile) }
            let network = try Network.open(file)
            self.network = network
            bounds = network.bounds()
        } catch {
            network = nil
            bounds = nil
            message = error.localizedDescription
        }
    }

    /// The first tap is the origin, the second the destination, and the next
    /// one starts again.
    func tap(_ point: Coordinate) {
        guard let network else { return }
        task?.cancel()
        do {
            guard let place = try network.snap(point: point) else {
                message = "No street near there."
                return
            }
            if let origin, destination == nil {
                destination = place
                task = Task { await find(from: origin.place, to: place.place, in: network) }
            } else {
                (origin, destination, route) = (place, nil, nil)
                message = "From \(place.name ?? "a street without a name"). Tap where to go."
            }
        } catch {
            message = error.localizedDescription
        }
    }

    private func find(from: Coordinate, to: Coordinate, in network: Network) async {
        do {
            let route = try await network.route(from: from, to: to)
            self.route = route
            message = String(
                format: "%.1f km, %.0f min", route.distance / 1000, route.duration / 60)
        } catch is CancellationError {
            // another tap came first
        } catch {
            message = error.localizedDescription
        }
    }
}

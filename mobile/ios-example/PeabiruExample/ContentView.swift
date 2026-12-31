import MapKit
import Peabiru
import SwiftUI

struct ContentView: View {
    @StateObject private var navigator = Navigator()

    var body: some View {
        VStack(spacing: 0) {
            MapReader { proxy in
                Map(initialPosition: start) {
                    if let origin = navigator.origin {
                        Marker("From", coordinate: .init(origin.place)).tint(.green)
                    }
                    if let destination = navigator.destination {
                        Marker("To", coordinate: .init(destination.place)).tint(.red)
                    }
                    if let route = navigator.route {
                        MapPolyline(coordinates: route.line.map { .init($0) })
                            .stroke(.blue, lineWidth: 6)
                    }
                }
                .onTapGesture { point in
                    if let place = proxy.convert(point, from: .local) {
                        navigator.tap(Coordinate(place))
                    }
                }
            }
            VStack {
                Text(navigator.message).font(.headline)
                // the streets of the network
                Text("© OpenStreetMap contributors").font(.caption2).foregroundStyle(.secondary)
            }
            .padding()
            List {
                ForEach(Array((navigator.route?.maneuvers ?? []).enumerated()), id: \.offset) {
                    ManeuverRow(maneuver: $0.element)
                }
            }
            .listStyle(.plain)
        }
        .task { showARoute() }
    }

    private var start: MapCameraPosition {
        guard let b = navigator.bounds else { return .automatic }
        return .region(
            MKCoordinateRegion(
                center: .init(latitude: (b.south + b.north) / 2, longitude: (b.west + b.east) / 2),
                span: .init(latitudeDelta: b.north - b.south, longitudeDelta: b.east - b.west)))
    }

    /// With the argument `-route`, the app starts with one, for a look at it
    /// without tapping: `simctl launch DEVICE org.strategicprojects.peabiru.example -route`.
    private func showARoute() {
        guard CommandLine.arguments.contains("-route") else { return }
        navigator.tap(Coordinate(latitude: -23.5426, longitude: -46.6318))
        navigator.tap(Coordinate(latitude: -23.5600, longitude: -46.6350))
    }
}

private struct ManeuverRow: View {
    let maneuver: Maneuver

    var body: some View {
        HStack {
            Image(systemName: symbol).frame(width: 32)
            VStack(alignment: .leading) {
                Text(what)
                Text(maneuver.name ?? maneuver.ref ?? "a street without a name")
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Text("\(Int(maneuver.distance)) m").monospacedDigit()
        }
    }

    /// The words of the maneuver as they are; an app writes its own
    /// sentences, in the language of the driver.
    private var what: String {
        let exit = maneuver.exit.map { "exit \($0)" }
        return [maneuver.type.word(), maneuver.modifier?.word(), exit]
            .compactMap { $0 }.joined(separator: ", ")
    }

    private var symbol: String {
        switch maneuver.type {
        case .depart: return "location.fill"
        case .arrive: return "flag.checkered"
        case .roundabout, .exitRoundabout: return "arrow.triangle.2.circlepath"
        default: break
        }
        switch maneuver.modifier {
        case .left, .sharpLeft: return "arrow.turn.up.left"
        case .right, .sharpRight: return "arrow.turn.up.right"
        case .slightLeft: return "arrow.up.left"
        case .slightRight: return "arrow.up.right"
        case .uturn: return "arrow.uturn.down"
        case .straight, nil: return "arrow.up"
        }
    }
}

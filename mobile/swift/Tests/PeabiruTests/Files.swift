// The files of the repository the tests read: the networks ../../make-networks.sh
// builds, and the tables and the trace that every package is tested with.

import Foundation

@testable import Peabiru

private let mobile = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()

func saved(_ name: String) -> URL {
    mobile.appendingPathComponent("swift/Tests/Networks/\(name).network")
}

/// A file of the tests of the JavaScript package, which are those of the
/// command line.
func shared(_ name: String) throws -> String {
    let file = mobile.deletingLastPathComponent().appendingPathComponent("js/tests/data/\(name)")
    return try String(contentsOf: file, encoding: .utf8)
}

/// The rows of a table, by the names of its columns; `nil` for an empty cell.
func table(_ name: String) throws -> [[String: String]] {
    let lines = try shared(name).split(whereSeparator: \.isNewline)
    let header = cells(lines[0])
    return lines.dropFirst().map { line in
        Dictionary(uniqueKeysWithValues: zip(header, cells(line)).filter { !$0.1.isEmpty })
    }
}

/// The cells of a line, of which those with commas are between quotes.
private func cells(_ line: Substring) -> [String] {
    var (out, quoted) = ([""], false)
    for c in line {
        if c == "\"" {
            quoted.toggle()
        } else if c == ",", !quoted {
            out.append("")
        } else {
            out[out.count - 1].append(c)
        }
    }
    return out
}

/// The places of `LINESTRING (lon lat, lon lat)`.
func line(wkt: String) -> [Coordinate] {
    wkt.dropFirst("LINESTRING (".count).dropLast().components(separatedBy: ", ").map { pair in
        let numbers = pair.split(separator: " ").map { Double($0)! }
        return Coordinate(latitude: numbers[1], longitude: numbers[0])
    }
}

/// The points of the first track of the trace of the tests.
func ride() throws -> [Coordinate] {
    let track = try shared("spo_ride.gpx").components(separatedBy: "</trkseg>")[0]
    return track.components(separatedBy: "<trkpt ").dropFirst().map { point in
        let parts = point.components(separatedBy: "\"")
        return Coordinate(latitude: Double(parts[1])!, longitude: Double(parts[3])!)
    }
}

/// The points of the sample.
func samplePoints() throws -> [(id: String, place: Coordinate)] {
    let file = mobile.deletingLastPathComponent()
        .appendingPathComponent("r/inst/extdata/spo/spo_points.csv")
    let lines = try String(contentsOf: file, encoding: .utf8).split(whereSeparator: \.isNewline)
    return lines.dropFirst().map { line in
        let row = cells(line)
        return (row[0], Coordinate(latitude: Double(row[2])!, longitude: Double(row[1])!))
    }
}

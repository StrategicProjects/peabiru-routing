// The Swift code against the library. What the calls compute is tested in the
// core and in ../../../tests; these check that it arrives in Swift whole, by the
// tables of the command line that all packages are tested with, and what is
// written in Swift.

import XCTest

@testable import Peabiru

final class NetworkTests: XCTestCase {
    /// A place on a street of the sample.
    let from = Coordinate(latitude: -23.5423191, longitude: -46.631847)

    func assertError(
        _ expected: String, _ work: () async throws -> Void,
        file: StaticString = #filePath, line: UInt = #line
    ) async {
        do {
            try await work()
            XCTFail("no error", file: file, line: line)
        } catch let error as PeabiruError {
            XCTAssertTrue(
                "\(error)".hasPrefix(expected), "\(error)", file: file, line: line)
            XCTAssertFalse(error.message.isEmpty, file: file, line: line)
            XCTAssertEqual(error.localizedDescription, error.message, file: file, line: line)
        } catch {
            XCTFail("\(error)", file: file, line: line)
        }
    }

    /// That maneuvers are the rows of a table, whose lines are parts of `line`.
    func assertSame(_ maneuvers: [Maneuver], _ rows: [[String: String]], line whole: [Coordinate]) {
        XCTAssertEqual(maneuvers.count, rows.count)
        let route = Route(
            duration: 0, distance: 0, tollDistance: nil, ferryDistance: nil, unpavedDistance: nil,
            notAvoided: [], line: whole, maneuvers: maneuvers)
        for (k, (m, row)) in zip(maneuvers, rows).enumerated() {
            XCTAssertEqual(m.type.word(), row["type"])
            XCTAssertEqual(m.modifier?.word(), row["modifier"])
            XCTAssertEqual(m.exit.map(String.init), row["exit"])
            XCTAssertEqual(m.name, row["name"])
            XCTAssertEqual(m.ref, row["ref"])
            XCTAssertEqual(m.destination, row["destination"])
            XCTAssertEqual(m.destinationRef, row["destination_ref"])
            XCTAssertEqual(m.junctionRef, row["junction_ref"])
            XCTAssertEqual(m.distance, Double(row["distance"]!))
            XCTAssertEqual(m.duration, Double(row["duration"]!))
            // in no table of a network without them
            XCTAssertEqual(m.tollDistance, row["toll_distance"].flatMap(Double.init))
            XCTAssertEqual(m.ferryDistance, row["ferry_distance"].flatMap(Double.init))
            XCTAssertEqual(m.unpavedDistance, row["unpaved_distance"].flatMap(Double.init))
            XCTAssertEqual(m.bearingBefore, row["bearing_before"].flatMap(Double.init))
            XCTAssertEqual(m.bearingAfter, row["bearing_after"].flatMap(Double.init))
            XCTAssertEqual(m.place.latitude, Double(row["lat"]!))
            XCTAssertEqual(m.place.longitude, Double(row["lon"]!))
            var line = line(wkt: row["geometry"]!)
            if line.count == 2, line[0] == line[1] { line.removeLast() }
            XCTAssertEqual(Array(route.line(after: k)), line)
        }
    }

    func testRoutesAreThoseOfTheCommandLine() async throws {
        let network = try Network.open(saved("with-transit"))
        let points = try samplePoints()
        let rows = try table("spo_directions.csv")
        // the pairs of js/tests/directions.test.mjs
        for (a, b) in [(21, 15), (13, 4), (0, 20)] {
            let (origin, destination) = (points[a], points[b])
            let expected = rows.filter {
                $0["from_id"] == origin.id && $0["to_id"] == destination.id
            }
            XCTAssertGreaterThan(expected.count, 2)
            let route = try await network.route(from: origin.place, to: destination.place)
            assertSame(route.maneuvers, expected, line: route.line)
            XCTAssertEqual(route.duration, route.maneuvers.map(\.duration).reduce(0, +))
            XCTAssertEqual(route.distance, route.maneuvers.map(\.distance).reduce(0, +))
            // the call that blocks is the same
            let blocking = try network.route(
                from: origin.place, to: destination.place, options: RouteOptions(),
                cancel: CancelToken())
            XCTAssertEqual(blocking, route)
        }
    }

    func testRoutesKeepOffWhatTheyAreAskedTo() async throws {
        let network = try Network.open(saved("river"))
        XCTAssertTrue(network.hasRoadFeatures())
        let places = try table("river_points.csv").map { row in
            (row["id"], Coordinate(latitude: Double(row["lat"]!)!, longitude: Double(row["lon"]!)!))
        }
        // of `--avoid toll,ferry,unpaved`, on a network without the car
        // hierarchy, which of two ways as fast may take the other
        let rows = try table("river_directions.csv")
        let options = RouteOptions(avoid: [.toll, .ferry, .unpaved])
        var (ferries, same) = (0, 0)
        for (from, origin) in places {
            for (to, destination) in places {
                let expected = rows.filter { $0["from_id"] == from && $0["to_id"] == to }
                let route = try await network.route(
                    from: origin, to: destination, options: options)
                let sum = { (column: String) in
                    expected.map { Double($0[column]!)! }.reduce(0, +)
                }
                XCTAssertEqual(route.duration, sum("duration"))
                XCTAssertEqual(route.tollDistance, sum("toll_distance"))
                XCTAssertEqual(
                    try XCTUnwrap(route.ferryDistance), sum("ferry_distance"), accuracy: 2)
                XCTAssertEqual(
                    try XCTUnwrap(route.unpavedDistance), sum("unpaved_distance"), accuracy: 2)
                let parts = expected.map { line(wkt: $0["geometry"]!) }
                if Set(parts.joined()) == Set(route.line) {
                    assertSame(route.maneuvers, expected, line: route.line)
                    same += 1
                }
                let left = expected[0]["not_avoided"]
                XCTAssertEqual(route.notAvoided, left == nil ? [] : [.ferry])
                XCTAssertTrue(left == nil || left == "ferry")
                ferries += left == nil ? 0 : 1
            }
        }
        XCTAssertEqual(ferries, 8)
        XCTAssertGreaterThan(same, 12)

        // the bridge is the fastest way
        let free = try await network.route(from: places[0].1, to: places[1].1)
        XCTAssertGreaterThan(try XCTUnwrap(free.tollDistance), 0)
        XCTAssertEqual(free.notAvoided, [])

        let plain = try Network.open(saved("sao-paulo"))
        XCTAssertFalse(plain.hasRoadFeatures())
        await assertError("NoRoadFeatures") {
            _ = try await plain.route(from: self.from, to: self.from, options: options)
        }
    }

    func testABearingTurnsTheStart() async throws {
        let network = try Network.open(saved("sao-paulo"))
        let points = try samplePoints().map(\.place)
        var turned = 0
        for point in points {
            var routes: [Route] = []
            for degrees in [20.0, 200] {
                let bearing = Bearing(degrees: degrees)
                let at = try XCTUnwrap(network.snap(point: point, bearing: bearing))
                if at.bearingAgrees {
                    XCTAssertLessThanOrEqual(abs(remainder(at.bearing - degrees, 360)), 90)
                }
                guard
                    let route = try? await network.route(
                        from: point, to: points[4], bearing: bearing)
                else { continue }
                XCTAssertEqual(route.maneuvers[0].place, at.place)
                routes.append(route)
            }
            if routes.count == 2, routes[0] != routes[1] { turned += 1 }
        }
        XCTAssertGreaterThan(turned, 10)
    }

    func testTheDefaultsOfTheOptions() {
        XCTAssertEqual(RouteOptions(), RouteOptions(maximumMinutes: 7 * 24 * 60, avoid: []))
        XCTAssertEqual(MatchOptions(), MatchOptions(radius: 50, accuracy: 10, maneuvers: false))
        XCTAssertEqual(Bearing(degrees: 1), Bearing(degrees: 1, tolerance: 90, accuracy: 10))
    }

    func testATraceIsMatchedAsByTheCommandLine() async throws {
        let network = try Network.open(saved("with-transit"))
        let trace = try ride()
        let matched = try await network.matchTrace(
            points: trace, options: MatchOptions(maneuvers: true))
        let id = try XCTUnwrap(table("spo_match_route.csv").first?["trace_id"])
        let mine = { (rows: [[String: String]]) in rows.filter { $0["trace_id"] == id } }

        let stretches = mine(try table("spo_match_route.csv"))
        XCTAssertEqual(matched.stretches.count, stretches.count)
        for (s, row) in zip(matched.stretches, stretches) {
            XCTAssertEqual(String(s.matched), row["matched"])
            XCTAssertEqual(String(s.firstPoint + 1), row["first_point"])
            XCTAssertEqual(String(s.lastPoint + 1), row["last_point"])
            XCTAssertEqual(s.distance, Double(row["distance"]!))
            XCTAssertEqual(s.duration, row["duration"].flatMap(Double.init))
            XCTAssertEqual(s.line, line(wkt: row["geometry"]!))
        }
        let maneuvers = mine(try table("spo_match_directions.csv"))
        assertSame(matched.stretches[0].maneuvers, maneuvers, line: matched.stretches[0].line)

        let points = mine(try table("spo_match_points.csv"))
        XCTAssertEqual(matched.points.count, trace.count)
        XCTAssertEqual(points.count, trace.count)
        for (p, row) in zip(matched.points, points) {
            XCTAssertEqual(String(p.stretch + 1), row["stretch"])
            XCTAssertEqual(p.place?.latitude, row["matched_lat"].flatMap(Double.init))
            XCTAssertEqual(p.place?.longitude, row["matched_lon"].flatMap(Double.init))
            XCTAssertEqual(p.distance, row["distance"].flatMap(Double.init))
            XCTAssertEqual(p.osmId.map(String.init), row["osm_id"])
        }
    }

    func testErrors() async throws {
        let network = try Network.open(saved("sao-paulo"))
        let far = Coordinate(latitude: -23.9, longitude: -46.9)
        let nowhere = Coordinate(latitude: .nan, longitude: 0)
        XCTAssertNil(try network.snap(point: far))
        await assertError("NoStreetNear") { _ = try await network.route(from: self.from, to: far) }
        do {
            _ = try await network.route(from: far, to: from)
            XCTFail()
        } catch PeabiruError.NoStreetNear(_, let end) {
            XCTAssertEqual(end, .origin)
        }
        await assertError("InvalidInput") {
            _ = try await network.route(from: nowhere, to: self.from)
        }
        await assertError("InvalidInput") {
            _ = try network.snap(point: self.from, bearing: Bearing(degrees: -1))
        }
        await assertError("TraceTooLong") {
            _ = try await network.matchTrace(points: Array(repeating: self.from, count: 10_001))
        }
        let bare = try Network.open(saved("no-hierarchy"))
        XCTAssertFalse(bare.hasCarHierarchy())
        XCTAssertTrue(bare.hasStreetNames())
        await assertError("NoCarHierarchy") {
            _ = try await bare.route(from: self.from, to: self.from)
        }
        await assertError("UnusableFile") { _ = try Network.open(path: "/none.network") }
        await assertError("UnusableFile") { try await Network.verify(path: "/none.network") }
    }

    func testADamagedFileIsFoundAndDoesNotEndTheProcess() async throws {
        let whole = saved("sao-paulo")
        try await Network.verify(path: whole.path)
        let data = try Data(contentsOf: whole)
        let points = try samplePoints().map(\.place)
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("damaged-\(UUID().uuidString).network")
        defer { try? FileManager.default.removeItem(at: file) }
        var failed = 0
        for part in 0..<20 {
            var damaged = data
            let start = 4096 + (data.count - 8192) / 20 * part
            damaged.replaceSubrange(start..<start + 2048, with: repeatElement(0x7f, count: 2048))
            // a new file each time: the one before may still be mapped
            try? FileManager.default.removeItem(at: file)
            try damaged.write(to: file)
            do {
                try await Network.verify(path: file.path)
                XCTFail("part \(part) passed")
            } catch PeabiruError.DamagedFile, PeabiruError.UnusableFile {}
            guard let network = try? Network.open(file) else { continue }
            for (a, b) in zip(points, points.dropFirst()) {
                do {
                    _ = try await network.route(from: a, to: b)
                } catch PeabiruError.InternalFailure {
                    failed += 1
                } catch is PeabiruError {}
            }
        }
        XCTAssertGreaterThan(failed, 0)
    }

    func testCancellingTheTaskStopsTheCall() async throws {
        let network = try Network.open(saved("sao-paulo"))
        let points = try samplePoints().map(\.place)
        let long = (0..<8_000).map { points[$0 % points.count] }
        let clock = { ProcessInfo.processInfo.systemUptime }
        var start = clock()
        _ = try await network.matchTrace(points: long)
        let whole = clock() - start

        let call = Task { try await network.matchTrace(points: long) }
        try await Task.sleep(nanoseconds: UInt64(whole / 10 * 1e9))
        start = clock()
        call.cancel()
        do {
            _ = try await call.value
            XCTFail("it was not cancelled")
        } catch is CancellationError {}
        XCTAssertLessThan(clock() - start, whole / 2)

        // before it starts
        let late = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await network.route(from: points[0], to: points[1])
        }
        do {
            _ = try await late.value
            XCTFail("it was not cancelled")
        } catch is CancellationError {}

        // the calls that block, by a token
        let token = CancelToken()
        token.cancel()
        XCTAssertTrue(token.isCancelled())
        await assertError("Cancelled") {
            _ = try network.route(
                from: points[0], to: points[1], options: RouteOptions(), cancel: token)
        }
    }

    func testManyTasksUseOneNetwork() async throws {
        let network = try Network.open(saved("sao-paulo"))
        let points = try samplePoints().map(\.place)
        var alone: [Route?] = []
        for point in points { alone.append(try? await network.route(from: points[0], to: point)) }
        XCTAssertGreaterThan(alone.compactMap { $0 }.count, 20)
        try await withThrowingTaskGroup(of: (Int, Route?).self) { group in
            for k in 0..<500 {
                let i = k % points.count
                group.addTask { (i, try? await network.route(from: points[0], to: points[i])) }
            }
            for try await (i, route) in group { XCTAssertEqual(route, alone[i]) }
        }
    }

    func testWhatTheNetworkHolds() throws {
        let network = try Network.open(saved("sao-paulo"))
        XCTAssertTrue(network.hasCarHierarchy() && network.hasStreetNames())
        let box = try XCTUnwrap(network.bounds())
        XCTAssertTrue((box.south...box.north).contains(from.latitude))
        XCTAssertTrue((box.west...box.east).contains(from.longitude))
    }
}

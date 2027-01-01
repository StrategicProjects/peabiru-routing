# Peabiru (Swift)

Car navigation without a connection, for iOS: routes with their maneuvers, map
matching and the place of a position on the streets, on an
[OpenStreetMap](https://www.openstreetmap.org) network in a file of the app.

This directory holds the crate `peabiru-mobile`, the part of the Rust core of
the [peabiru](../README.md) packages that navigation needs, and the Swift package
`Peabiru` over it, made with [UniFFI](https://mozilla.github.io/uniffi-rs/).

**Status**: early development. The package is not published: it is built from a
clone, and the interface may still change.

## Build

It needs a Mac with Apple silicon, Xcode 16 or later (27.3 is the one it was
tried with), and Rust 1.96 or later with the targets of iOS (the core itself
still builds with 1.81):

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin
bash mobile/build-ios.sh       # PeabiruFFI.xcframework and the Swift code, into swift/
bash mobile/make-networks.sh   # the small networks of the tests and of the app
swift test --package-path mobile/swift
```

`mobile/swift` is then a local package: in Xcode, File > Add Package
Dependencies > Add Local. It runs on iOS 15 and macOS 12 or later. macOS is
there so that the tests run without a simulator.

There is no library for the simulator of Intel Macs. A build for "any iOS
simulator" asks for one: exclude it with the build setting
`EXCLUDED_ARCHS[sdk=iphonesimulator*] = x86_64`, as the sample app does.

`ios-example/` is an app in SwiftUI and MapKit: two taps give a route, drawn on
the map, and the list of its maneuvers.

```sh
cd mobile/ios-example
xcodebuild build -project PeabiruExample.xcodeproj -scheme PeabiruExample \
  -destination 'generic/platform=iOS Simulator'
```

The network in it is the São Paulo sample of the repository (252 KB; map data
© OpenStreetMap contributors, ODbL).

## A network for an app

Built once on a computer, with the command-line tool, and copied to the app or
downloaded by it:

```sh
peabiru build chile.osm.pbf --street-names --car-hierarchy --car-only \
    --save-network chile.network --mappable
```

The four options matter: without the names of the streets there are no
maneuvers, without the car hierarchy no routes, and a file saved without
`--mappable` is refused, because it would be read whole into memory.
`--car-only` leaves out what a car does not use.

`--road-features` adds the tolls, the unpaved streets and the ferries that take
cars, which routes may then use, and which `RouteOptions.avoid` keeps them off. With
`--surface-speeds` cars are slower on gravel, earth and other bad surfaces, by
factors that are peabiru's own choice (see `peabiru build --help`).

## Use

```swift
import CoreLocation
import Peabiru

try await Network.verify(path: file.path)   // once, after a download
let network = try Network.open(file)        // some milliseconds, whatever its size

// a car that moves: the route sets off the way it is going
let here: CLLocation = ...
let route = try await network.route(
    from: Coordinate(here.coordinate),
    to: Coordinate(latitude: -33.0472, longitude: -71.6127),
    bearing: Bearing(here))
print(route.distance, route.duration)       // metres, seconds driven on the streets
for (i, m) in route.maneuvers.enumerated() {
    print(m.type, m.modifier as Any, m.name ?? "", m.distance, route.line(after: i).count)
}

// on a network built with --road-features
let free = try await network.route(
    from: Coordinate(here.coordinate), to: Coordinate(latitude: -33.0472, longitude: -71.6127),
    options: RouteOptions(avoid: [.toll, .unpaved]))
print(free.tollDistance ?? 0, free.unpavedDistance ?? 0, free.notAvoided)

// where it is now, for each position (on any thread, some microseconds)
if let at = try network.snap(point: Coordinate(here.coordinate), bearing: Bearing(here)) {
    print(at.name ?? "", at.place, at.bearing)
}

// the streets of a trace
let matched = try await network.matchTrace(points: trace, options: MatchOptions(maneuvers: true))
```

- **Maneuvers** have the types and modifiers of the route steps of OSRM, as enums
  (`.turn`, `.sharpRight`) and, with `word()`, as its words (`"turn"`, `"sharp
  right"`). The text to show or to say is left to the app.
- **Tolls, ferries and unpaved streets**: what is in `avoid` is a ban, however much
  longer the way is. The streets of the two points may have it, and so may the
  fastest way out of a place that has nothing else around it; when there is still no
  route, as few of them as possible are given up, tolls first and unpaved
  streets last, and `notAvoided` says which. Only when no route gets to the one-way
  street of a destination even so does it meet another, the nearest with two ways. Routes and maneuvers have the metres of
  each, `nil` on a network built without `--road-features`, where a route that is
  to avoid something is the error `NoRoadFeatures`. Many unpaved streets are a guess,
  because OpenStreetMap does not say what most small roads are made of.
- **Errors** are a `PeabiruError`: `UnusableFile`, `DamagedFile`,
  `NoCarHierarchy`, `NoStreetNames`, `NoRoadFeatures`, `InvalidInput`,
  `TraceTooLong`, `NoStreetNear` (which says the `end`), `NoRoute`,
  `InternalFailure` and `Cancelled`.
- **Cancelling** the task of an `async` call stops it, and it throws
  `CancellationError`. A `CancelToken` does the same for the calls that block the
  thread, which have the same names and take one (`cancel:`). The core looks at
  it between the points of a trace, not inside a route nor inside `verify`,
  which end first.
- **Tasks**: any number of them may use one `Network` at the same time. As many
  calls are computed at once as the device has cores; the others wait.
- **Damaged files**: opening one does not check its contents. A call on it may
  give a wrong answer or `InternalFailure`, or not end; `verify` finds the damage.
  It cannot tell a file made up on purpose, whose numbers agree with each other and
  with its checksum, and whose routes may be wrong: whoever distributes network files
  should publish a cryptographic hash of them (such as SHA-256) or sign them, for the
  app to check.
- **The file** must not be written to or cut short while it is open: the system
  ends an app that reads a part that is gone. Write a new one beside it and
  rename it over the old. For the same reason a file that must be read while the
  device is locked cannot have the protection `complete`; the one files get by
  default (until the first unlock) is enough.

## Memory

iOS ends an app that takes too much, so every call here has a bounded memory,
whatever the size of the network. The file is mapped: the parts in use are
pages that the system can drop, and are not counted as memory of the app.

Measured on a Mac (Apple silicon), with the network of Chile (1.7 million
vertices, a file of 561 MB), as what a call of the core takes at most besides the
network, before the results are copied to Swift:

| Call | Memory | Pages of the file | Time, file in memory |
|---|---|---|---|
| `open` | 3 KB | 1 MB | 1 to 10 ms |
| `route`, 6 km | 66 KB | 42 MB | 0.6 ms |
| `route`, 501 km | 381 KB | 119 MB | 6 ms |
| `route`, 3,060 km | 1.9 MB | 233 MB | 40 ms |
| `snap` | less than 0.1 MB | a few MB | 0.03 ms |
| `matchTrace`, 10 minutes at a point per second (8 km) | 0.8 MB | 24 MB | 22 ms |
| `matchTrace`, an hour (92 km) | 5.2 MB | 53 MB | 61 ms |
| `verify` | 0.2 MB | the whole file | 1.3 s |

The first route of a process takes 0.3 to 0.6 s when the file is not in memory
yet. Nothing was measured on a phone.

The limits that keep it so:

- **`route` and `matchTrace` need the car hierarchy.** The search that would
  answer without it makes tables of the whole network (212 MB for Chile).
- **A trace has at most 10,000 points**, near three hours at a point per second,
  **and 5,000 km** in straight lines from each point to the next. On the network
  of Helsinki 10,000 points of a drive (140 to 248 km) took 8 to 10 MB and 0.14 to
  0.21 s, and 4,950 km between places all over the city, tens of km apart, 15 MB
  and 2.2 s. Radii and accuracies of hundreds of metres take more: 54 MB and 29 s
  for these places with a radius of 1,000 m and an accuracy of 250 m.
- **How long a cancelled `matchTrace` goes on**: under 10 ms for the drives, and
  up to 0.3 s between points tens of km apart.
- **A route has no limit of its own but a week of driving**
  (`RouteOptions.maximumMinutes`, 10,080, a limit for `Route.duration`): its memory
  grows with its length and not with the limit. The two hours of the other peabiru
  packages are not used here.

## Size

The library of a device is 7.7 MB, most of which the linker leaves out: the
sample app, in all, is 1.2 MB without its symbols and its network.

## What is not here

Android, for which the same crate is meant, later; public transport, walking and
cycling; building a network on the phone; traffic; and the parts of a navigation
app that are not routing (voice, the map, telling when the car left the route).

## Licences

peabiru is under the MIT licence (`LICENSE`), with the notices of the works it
derives from in `LICENSE-THIRD-PARTY`. `LICENSE-RUST-CRATES` has those of the
crates in the library. One of them, UniFFI, is under the
[MPL-2.0](https://www.mozilla.org/MPL/2.0/), which does not extend to the code
that uses it: an app may have any licence, but whoever gets it must be told where
the source of UniFFI is. The notices say so. (The Swift code that UniFFI
generates has text of its templates in it; keep the notice with that too.) Show the three files (they are also
inside `PeabiruFFI.xcframework`) where the app lists its licences. An app that
shows OpenStreetMap data must also say
[where it comes from](https://www.openstreetmap.org/copyright).

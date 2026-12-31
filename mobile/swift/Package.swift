// swift-tools-version: 5.9
// The Swift package Peabiru. PeabiruFFI.xcframework and
// Sources/Peabiru/Generated are made by ../build-ios.sh, which comes first.

import PackageDescription

let package = Package(
    name: "Peabiru",
    platforms: [.iOS(.v15), .macOS(.v12)],
    products: [
        .library(name: "Peabiru", targets: ["Peabiru"])
    ],
    targets: [
        .binaryTarget(name: "PeabiruFFI", path: "PeabiruFFI.xcframework"),
        .target(name: "Peabiru", dependencies: ["PeabiruFFI"]),
        .testTarget(name: "PeabiruTests", dependencies: ["Peabiru"]),
    ]
)

//! The part of [`peabiru_core`] that car navigation needs, for Swift.
//!
//! [UniFFI](https://mozilla.github.io/uniffi-rs/) makes the C functions and
//! the Swift code of the package `Peabiru` (`swift/`) from what is exported
//! here; `build-ios.sh` builds it. The `async` functions are written in Swift
//! over the blocking ones of this crate, because what there is to do is
//! computing, not waiting: an `async` function of Rust would compute on the
//! threads that Swift keeps for its tasks, and UniFFI does not tell it when
//! the task is cancelled.
//!
//! Every call exported here has a bounded memory, whatever the size of the
//! network: see `README.md`.

mod error;
mod network;
mod types;

pub use error::{PeabiruError, RouteEnd};
pub use network::{verify_network, CancelToken, Network};
pub use types::{
    Bearing, Bounds, Coordinate, Maneuver, ManeuverModifier, ManeuverType, MatchOptions,
    MatchedPoint, MatchedStretch, MatchedTrace, RoadFeature, Route, RouteOptions, StreetPosition,
};

uniffi::setup_scaffolding!();

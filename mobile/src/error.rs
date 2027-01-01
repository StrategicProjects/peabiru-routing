//! What goes wrong, as typed errors, and the panics made into one.

use peabiru_core::RouteError;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Why a call gave no result. Every case has a `message` for the developer,
/// in English.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi::export(Eq)]
pub enum PeabiruError {
    /// The file cannot be read, is no saved network, was written by another
    /// version of peabiru, or was not saved to be used from its file.
    UnusableFile { message: String },
    /// The contents of the file are not those that were saved.
    DamagedFile { message: String },
    /// The network was built without the car hierarchy, which `route` and
    /// `matchTrace` need.
    NoCarHierarchy { message: String },
    /// The network was built without the names of the streets, which
    /// maneuvers need.
    NoStreetNames { message: String },
    /// The network was built without its tolls, ferries and unpaved streets,
    /// which `RouteOptions.avoid` needs.
    NoRoadFeatures { message: String },
    /// A coordinate, a bearing or an option is out of range.
    InvalidInput { message: String },
    /// The trace has more points, or is longer, than one call takes: cut it
    /// and match its parts.
    TraceTooLong { message: String },
    /// No street that a car may use is within 1,600 m of an end of the route.
    NoStreetNear { message: String, end: RouteEnd },
    /// There is no way by car between the two points, or only one longer
    /// than the option `maximumMinutes`.
    NoRoute { message: String },
    /// The call was cancelled. The `async` functions throw
    /// `CancellationError` instead.
    Cancelled { message: String },
    /// The engine failed. A damaged file does this: `Network.verify(path:)`
    /// checks one. On a file that passes, it is a defect to report.
    InternalFailure { message: String },
}

/// An end of a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RouteEnd {
    Origin,
    Destination,
}

impl std::fmt::Display for PeabiruError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use PeabiruError::*;
        match self {
            UnusableFile { message }
            | DamagedFile { message }
            | NoCarHierarchy { message }
            | NoStreetNames { message }
            | NoRoadFeatures { message }
            | InvalidInput { message }
            | TraceTooLong { message }
            | NoStreetNear { message, .. }
            | NoRoute { message }
            | Cancelled { message }
            | InternalFailure { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for PeabiruError {}

impl PeabiruError {
    pub(crate) fn invalid(message: impl Into<String>) -> PeabiruError {
        PeabiruError::InvalidInput {
            message: message.into(),
        }
    }

    pub(crate) fn cancelled() -> PeabiruError {
        RouteError::Cancelled.into()
    }
}

impl From<RouteError> for PeabiruError {
    fn from(e: RouteError) -> PeabiruError {
        let message = e.to_string();
        match e {
            RouteError::Cancelled => PeabiruError::Cancelled { message },
            // The hierarchy is known to be there and no scenario is given,
            // so what is left for the core to say of `hierarchy_only` is
            // that the hierarchy does not lead along the streets.
            _ => match message.strip_prefix("hierarchy_only: ") {
                Some(why) => PeabiruError::DamagedFile {
                    message: why.to_string(),
                },
                None => PeabiruError::InvalidInput { message },
            },
        }
    }
}

/// Run a call, with a panic of the engine made into an error. UniFFI would
/// not let a panic through either, but it gives Swift an error of a type
/// that is internal to it.
///
/// Nothing is left half done by a panic: the calls read the network and
/// write to memory of their own.
pub(crate) fn guarded<T>(
    work: impl FnOnce() -> Result<T, PeabiruError>,
) -> Result<T, PeabiruError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<&str>().copied();
        let text = text.or_else(|| panic.downcast_ref::<String>().map(String::as_str));
        Err(PeabiruError::InternalFailure {
            message: format!(
                "the routing engine failed, as it does on a damaged file, which \
                 Network.verify(path:) finds: {}",
                text.unwrap_or("no message")
            ),
        })
    })
}

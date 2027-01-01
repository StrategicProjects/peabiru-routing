//! The error of building a network.

use crate::gtfs::GtfsError;
use crate::osm::pbf::PbfError;
use std::fmt;

/// Why a network could not be built: a file or directory that cannot be
/// read, a malformed or empty `.pbf` file, a malformed GTFS feed or one
/// with errors of priority `HIGH`, or a directory without a `.pbf`
/// file. Or why a saved network could not be written or read back
/// ([`Network::save`](crate::Network::save),
/// [`Network::load`](crate::Network::load)). The message names the file
/// at fault.
#[derive(Debug)]
pub struct NetworkError(Repr);

#[derive(Debug)]
enum Repr {
    Io(std::io::Error),
    Osm(PbfError),
    Gtfs(GtfsError),
    /// The data directory holds no `.pbf` file.
    NoPbf(std::path::PathBuf),
    /// The elevation raster cannot be read or applied.
    Elevation(std::path::PathBuf, String),
    /// [`BuildOptions::cancel`](crate::BuildOptions::cancel) was cancelled.
    Cancelled,
    /// The name of a GTFS feed given to a build with
    /// [`BuildOptions::car_only`](crate::BuildOptions::car_only).
    CarOnly(std::path::PathBuf),
    /// Build options that make no sense.
    Options(String),
    /// A saved network that cannot be read, and its file if it is one.
    Saved(Option<std::path::PathBuf>, String),
}

impl NetworkError {
    pub(crate) fn io(e: std::io::Error) -> Self {
        NetworkError(Repr::Io(e))
    }

    pub(crate) fn no_pbf(dir: &std::path::Path) -> Self {
        NetworkError(Repr::NoPbf(dir.to_path_buf()))
    }

    pub(crate) fn elevation(file: &std::path::Path, msg: String) -> Self {
        NetworkError(Repr::Elevation(file.to_path_buf(), msg))
    }

    pub(crate) fn saved(file: Option<&std::path::Path>, msg: String) -> Self {
        NetworkError(Repr::Saved(file.map(std::path::Path::to_path_buf), msg))
    }

    pub(crate) fn car_only(feed: &std::path::Path) -> Self {
        NetworkError(Repr::CarOnly(feed.to_path_buf()))
    }

    pub(crate) fn options(msg: String) -> Self {
        NetworkError(Repr::Options(msg))
    }

    pub(crate) fn cancelled() -> Self {
        NetworkError(Repr::Cancelled)
    }

    /// Whether the build was stopped by its
    /// [`BuildOptions::cancel`](crate::BuildOptions::cancel).
    pub fn is_cancelled(&self) -> bool {
        matches!(self.0, Repr::Cancelled)
    }

    // Constructors rather than `From` impls, which would show the internal
    // error types in the documentation.
    pub(crate) fn osm(e: PbfError) -> Self {
        NetworkError(Repr::Osm(e))
    }

    pub(crate) fn gtfs(e: GtfsError) -> Self {
        NetworkError(Repr::Gtfs(e))
    }

    /// When the build failed because GTFS feeds have errors of priority
    /// `HIGH`: each such feed, as named
    /// in the build, with its number of `HIGH` errors, in loading order.
    /// [`gtfs_errors`](crate::gtfs_errors) lists the errors. `None` for any
    /// other error.
    pub fn high_priority_gtfs_errors(&self) -> Option<Vec<(&std::path::Path, usize)>> {
        match &self.0 {
            Repr::Gtfs(GtfsError::HighPriority(feeds)) => {
                Some(feeds.iter().map(|(p, n)| (p.as_path(), *n)).collect())
            }
            _ => None,
        }
    }
}

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Io(e) => write!(f, "{e}"),
            Repr::Osm(e) => write!(f, "{e}"),
            Repr::Gtfs(e) => write!(f, "{e}"),
            Repr::Elevation(file, msg) => write!(f, "{}: {msg}", file.display()),
            Repr::Saved(Some(file), msg) => write!(f, "{}: {msg}", file.display()),
            Repr::Saved(None, msg) => write!(f, "{msg}"),
            Repr::CarOnly(feed) => write!(
                f,
                "{}: a network for cars alone (car_only) has no public transport: leave the \
                 GTFS feeds out, or build it without car_only",
                feed.display()
            ),
            Repr::Options(msg) => write!(f, "{msg}"),
            Repr::Cancelled => write!(f, "the build was cancelled"),
            Repr::NoPbf(dir) => {
                write!(f, "{}: the directory has no .pbf file", dir.display())
            }
        }
    }
}

impl std::error::Error for NetworkError {}

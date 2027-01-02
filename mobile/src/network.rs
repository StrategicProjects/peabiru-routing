//! The network and its calls.

use crate::error::{guarded, RouteEnd};
use crate::types::{
    Bearing, Bounds, Coordinate, MatchOptions, MatchedTrace, Route, RouteOptions, StreetPosition,
    MOST_MINUTES,
};
use crate::PeabiruError;
use peabiru_core as core;
use std::sync::Arc;

/// The format of the files that are used in place.
const MAPPABLE: u32 = 4;

/// The most points `matchTrace` takes in one call, and the most metres in a
/// straight line from each to the next, all together. The memory of a call
/// grows with both: with the points where they are close to each other, and
/// with the streets between them where they are not (`README.md` has the
/// measurements).
const MOST_POINTS: usize = 10_000;
const MOST_METRES: f64 = 5_000_000.0;

/// Stops a call from another thread. The `async` functions make one of their
/// own and cancel it with their task; it is for the calls that block.
///
/// One that was cancelled stays so: make another for the next call.
#[derive(Debug, Default, uniffi::Object)]
pub struct CancelToken(core::CancelToken);

#[uniffi::export]
impl CancelToken {
    #[uniffi::constructor]
    pub fn new() -> CancelToken {
        CancelToken::default()
    }

    /// Ask the calls that were given this token to stop: they throw
    /// `PeabiruError.Cancelled`.
    pub fn cancel(&self) {
        self.0.cancel();
    }

    /// Whether `cancel()` was called.
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}

impl CancelToken {
    fn check(&self) -> Result<(), PeabiruError> {
        match self.is_cancelled() {
            true => Err(PeabiruError::cancelled()),
            false => Ok(()),
        }
    }
}

/// The streets of a region, used from a saved file: routes, map matching and
/// the place of a point on the streets, by car and without a connection.
///
/// The file is mapped into memory, not read: opening it takes milliseconds
/// whatever its size, and the system keeps in memory the parts in use while
/// there is room. It must not be written to nor cut short while the network
/// is in use; to replace it, write the new file beside it and rename it over
/// the old one.
///
/// A network is not changed by its calls. Any number of tasks and threads may
/// use one at the same time.
#[derive(uniffi::Object)]
pub struct Network(core::Network);

#[uniffi::export]
impl Network {
    /// Open the file of a network that was saved to be used in place
    /// (`peabiru build ... --save-network FILE --mappable`).
    ///
    /// Only the header and the lengths of its tables are checked: a damaged
    /// file may open, and a call on it may then fail or give a wrong answer.
    /// Call `Network.verify(path:)`, which checks it whole, once after a file
    /// is downloaded or copied. A network with public transport has
    /// that read into memory, though nothing here uses it: build one for cars
    /// alone (`--car-only`).
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Network, PeabiruError> {
        guarded(|| {
            let unusable = |message: String| PeabiruError::UnusableFile { message };
            // any other format would be read whole into memory
            let saved = core::unstable::saved_sections(&path);
            let format = saved.map_err(|e| unusable(e.to_string()))?.format;
            if format != MAPPABLE {
                return Err(unusable(format!(
                    "{path}: the network was not saved to be used from its file (it is of format \
                     {format}): save it with `--mappable`"
                )));
            }
            let network = core::Network::open(&path);
            network.map(Network).map_err(|e| unusable(e.to_string()))
        })
    }

    /// Whether it has the car hierarchy, which `route` and `matchTrace` need.
    pub fn has_car_hierarchy(&self) -> bool {
        self.0.has_car_hierarchy()
    }

    /// Whether it has the names of the streets, which maneuvers, and so
    /// `route`, need.
    pub fn has_street_names(&self) -> bool {
        self.0.has_street_names()
    }

    /// Whether it knows its tolls, its ferries and its unpaved streets, which
    /// `RouteOptions.avoid` needs.
    pub fn has_road_features(&self) -> bool {
        self.0.has_road_features()
    }

    /// The box its streets are in, ferries left out; `nil` for a network
    /// without streets.
    pub fn bounds(&self) -> Option<Bounds> {
        let [west, south, east, north] = self.0.street().bbox();
        (west <= east).then_some(Bounds {
            south,
            west,
            north,
            east,
        })
    }

    /// The fastest way by car from a point to another, with what the driver
    /// is told. It blocks the thread for some milliseconds, more when the
    /// parts of the file it needs are not in memory; the function of the same
    /// name without `cancel` is `async`.
    ///
    /// Each point meets the nearest street a car may use, within 1,600 m. An
    /// origin at a junction may be left by any street there.
    /// A destination on a one-way street that no trip gets to by that street
    /// meets the nearest street with two ways instead.
    /// With the bearing of a car that moves the origin meets the street that
    /// suits its place and its bearing best, and the route sets off that way.
    ///
    /// Cancelling is seen before and after the route is computed, not
    /// meanwhile.
    #[uniffi::method(default(bearing = None))]
    pub fn route(
        &self,
        from: Coordinate,
        to: Coordinate,
        bearing: Option<Bearing>,
        options: RouteOptions,
        cancel: Arc<CancelToken>,
    ) -> Result<Route, PeabiruError> {
        guarded(|| {
            from.check("the origin")?;
            to.check("the destination")?;
            let minutes = options.maximum_minutes;
            if !(1..=MOST_MINUTES).contains(&minutes) {
                return Err(PeabiruError::invalid(format!(
                    "maximumMinutes must be from 1 to {MOST_MINUTES}, got {minutes}"
                )));
            }
            self.needs_names("a route")?;
            self.needs_hierarchy("a route")?;
            if !options.avoid.is_empty() && !self.0.has_road_features() {
                let message = missing("avoid", "the tolls, ferries and unpaved streets")
                    + ", and with --road-features";
                return Err(PeabiruError::NoRoadFeatures { message });
            }
            let mut p = core::DrivingParams::default();
            p.max_car_time = minutes as i32;
            p.max_trip_duration = minutes as i32;
            p.bearings = bearing.map(|b| Some(b.into())).into_iter().collect();
            p.avoid = options.avoid.iter().map(|&f| f.into()).collect();
            p.hierarchy_only = true;
            p.n_threads = 1;
            p.cancel = cancel.0.clone();
            let (origins, destinations) = ([from.lat_lon()], [to.lat_lon()]);
            let mut trips = core::driving_directions(&self.0, &origins, &destinations, &p)?;
            let rows = trips.pop().unwrap_or_default();
            if rows.is_empty() {
                return Err(self.no_route(from, to, bearing, minutes));
            }
            Ok(Route::of(rows))
        })
    }

    /// The streets that a car followed, from the points of its trace, in the
    /// order they were passed by. At most 10,000 points and 5,000 km: cut a
    /// longer trace and match its parts. It blocks the thread, for some tens of
    /// milliseconds for an hour of points; the function of the same name
    /// without `cancel` is `async`. Cancelling is seen from one point to the
    /// next.
    pub fn match_trace(
        &self,
        points: Vec<Coordinate>,
        options: MatchOptions,
        cancel: Arc<CancelToken>,
    ) -> Result<MatchedTrace, PeabiruError> {
        guarded(|| {
            for (i, p) in points.iter().enumerate() {
                p.check(&format!("point {i} of the trace"))?;
            }
            check_length(&points)?;
            // Without it, two points more than 1 km apart make the core
            // compute, and keep, tables of the whole network.
            self.needs_hierarchy("map matching")?;
            if options.maneuvers {
                self.needs_names("the maneuvers of a trace")?;
            }
            let mut p = core::MatchParams::default();
            p.radius = options.radius;
            p.gps_accuracy = options.accuracy;
            p.directions = options.maneuvers;
            p.n_threads = 1;
            p.cancel = cancel.0.clone();
            cancel.check()?;
            let points = points.into_iter().map(Coordinate::lat_lon).collect();
            let trace = core::Trace::new("", points);
            let mut matched = core::match_trace(&self.0, &[trace], &p)?;
            cancel.check()?;
            Ok(MatchedTrace::of(matched.pop().unwrap_or_default()))
        })
    }

    /// Where a point is on the streets of cars: the place where a route from
    /// it starts. `nil` when there is no street within 1,600 m.
    ///
    /// Without a bearing it is on the nearest street that a car may stop on;
    /// with that of a car that moves, on the one that suits its place and its
    /// bearing best, a motorway or a tunnel too. It takes some tens of
    /// microseconds, and so may be called for each position on the main
    /// thread.
    #[uniffi::method(default(bearing = None))]
    pub fn snap(
        &self,
        point: Coordinate,
        bearing: Option<Bearing>,
    ) -> Result<Option<StreetPosition>, PeabiruError> {
        guarded(|| {
            point.check("the point")?;
            self.position(point, bearing)
        })
    }
}

impl Network {
    fn position(
        &self,
        point: Coordinate,
        bearing: Option<Bearing>,
    ) -> Result<Option<StreetPosition>, PeabiruError> {
        let mut p = core::SnapParams::default();
        p.bearing = bearing.map(core::Bearing::from);
        let at = core::snap_to_street(&self.0, point.latitude, point.longitude, &p)?;
        Ok(at.map(StreetPosition::from))
    }

    /// Why there is no way between two points: one has no street near, or
    /// there is none.
    fn no_route(
        &self,
        from: Coordinate,
        to: Coordinate,
        bearing: Option<Bearing>,
        minutes: u32,
    ) -> PeabiruError {
        let ends = [
            (from, bearing, RouteEnd::Origin, "the origin"),
            (to, None, RouteEnd::Destination, "the destination"),
        ];
        for (point, bearing, end, what) in ends {
            match self.position(point, bearing) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return PeabiruError::NoStreetNear {
                        message: format!("no street that a car may use is near {what}"),
                        end,
                    }
                }
                Err(e) => return e,
            }
        }
        PeabiruError::NoRoute {
            message: format!(
                "there is no way by car between the two points that takes {minutes} minutes or \
                 less"
            ),
        }
    }

    fn needs_hierarchy(&self, what: &str) -> Result<(), PeabiruError> {
        if self.0.has_car_hierarchy() {
            return Ok(());
        }
        let message = missing(what, "the car hierarchy");
        Err(PeabiruError::NoCarHierarchy { message })
    }

    fn needs_names(&self, what: &str) -> Result<(), PeabiruError> {
        if self.0.has_street_names() {
            return Ok(());
        }
        let message = missing(what, "the names of the streets");
        Err(PeabiruError::NoStreetNames { message })
    }
}

/// An error for a trace of more than one call takes.
fn check_length(points: &[Coordinate]) -> Result<(), PeabiruError> {
    let too_long = |what: String| {
        let message = format!("the trace {what} at most: cut it and match its parts");
        Err(PeabiruError::TraceTooLong { message })
    };
    let n = points.len();
    if n > MOST_POINTS {
        return too_long(format!("has {n} points, and one call takes {MOST_POINTS}"));
    }
    let metres: f64 = points.windows(2).map(|w| w[0].metres_to(w[1])).sum();
    if metres > MOST_METRES {
        return too_long(format!(
            "is {:.0} km long, and one call takes {:.0} km",
            metres / 1000.0,
            MOST_METRES / 1000.0
        ));
    }
    Ok(())
}

/// What to say of a network without something, and how to build one with it.
fn missing(what: &str, part: &str) -> String {
    format!(
        "{what} needs {part}, which this network was built without: build it with `peabiru build \
         EXTRACT.osm.pbf --street-names --car-hierarchy --car-only --save-network FILE --mappable`"
    )
}

/// Check the whole file of a saved network: the work of
/// `Network.verify(path:)`, blocking the thread. It reads all of the file,
/// some seconds for that of a large country, in little memory. Cancelling is
/// seen before and after, not meanwhile. This finds damage, and cannot tell a
/// file made up on purpose: for that, check a cryptographic hash or a signature.
#[uniffi::export]
pub fn verify_network(path: String, cancel: Arc<CancelToken>) -> Result<(), PeabiruError> {
    guarded(|| {
        cancel.check()?;
        let network = Network::open(path.clone())?;
        network.0.verify().map_err(|e| PeabiruError::DamagedFile {
            message: format!("{path}: {e}"),
        })?;
        cancel.check()
    })
}

//! The values the calls take and give, and how they are made from those of
//! the core. The comments on them are the documentation of the Swift types.

use crate::PeabiruError;
use peabiru_core as core;
use std::collections::HashSet;

/// A place, in degrees (WGS 84).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Coordinate {
    pub latitude: f64,
    pub longitude: f64,
}

impl Coordinate {
    /// From `[lon, lat]`, as the core writes lines.
    fn of([longitude, latitude]: [f64; 2]) -> Coordinate {
        Coordinate {
            latitude,
            longitude,
        }
    }

    pub(crate) fn lat_lon(self) -> (f64, f64) {
        (self.latitude, self.longitude)
    }

    /// Metres to another, in a straight line on a sphere.
    pub(crate) fn metres_to(self, other: Coordinate) -> f64 {
        let [a, b] = [self, other].map(|c| (c.latitude.to_radians(), c.longitude.to_radians()));
        let half = |x: f64| (x / 2.0).sin().powi(2);
        let h = half(b.0 - a.0) + a.0.cos() * b.0.cos() * half(b.1 - a.1);
        2.0 * 6_371_009.0 * h.sqrt().min(1.0).asin()
    }

    /// An error, naming the point, unless it is a place on Earth.
    pub(crate) fn check(self, what: &str) -> Result<(), PeabiruError> {
        // a NaN is on no side of a limit
        if self.latitude.abs() <= 90.0 && self.longitude.abs() <= 180.0 {
            return Ok(());
        }
        Err(PeabiruError::invalid(format!(
            "{what} is not a place in degrees: latitude {}, longitude {}",
            self.latitude, self.longitude
        )))
    }
}

fn line_of(points: &[[f64; 2]]) -> Vec<Coordinate> {
    points.iter().map(|&p| Coordinate::of(p)).collect()
}

/// Where a car that moves is heading, for `route` to set off that way and
/// for the street it is on to be told from those near it.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Bearing {
    /// Degrees from north, clockwise, from 0 to 360, as `CLLocation.course`
    /// (which is negative when it is not known: give no bearing then).
    pub degrees: f64,
    /// The largest difference between the bearing of the car and that of a
    /// street that agrees with it, degrees either way, from 0 to 180.
    #[uniffi(default = 90.0)]
    pub tolerance: f64,
    /// How far the point is from where the car is, in metres (a standard
    /// deviation, as `CLLocation.horizontalAccuracy`): more than 0 and at
    /// most 1,000. The larger, the farther from the point a street that suits
    /// the bearing better than the nearest one may be.
    #[uniffi(default = 10.0)]
    pub accuracy: f64,
}

impl From<Bearing> for core::Bearing {
    fn from(b: Bearing) -> core::Bearing {
        let mut out = core::Bearing::new(b.degrees);
        out.tolerance = b.tolerance;
        out.accuracy = b.accuracy;
        out
    }
}

/// The longest route looked for, minutes: a week of driving.
pub(crate) const MOST_MINUTES: u32 = 7 * 24 * 60;

/// What a route can keep off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum RoadFeature {
    /// A street with a toll.
    Toll,
    /// A ferry that takes cars.
    Ferry,
    /// A street that is not paved, or, where OpenStreetMap does not say, that
    /// is taken for one by its kind and by the streets around it.
    Unpaved,
}

impl From<RoadFeature> for core::RoadFeature {
    fn from(f: RoadFeature) -> core::RoadFeature {
        match f {
            RoadFeature::Toll => core::RoadFeature::Toll,
            RoadFeature::Ferry => core::RoadFeature::Ferry,
            RoadFeature::Unpaved => core::RoadFeature::Unpaved,
        }
    }
}

/// Those of a list of the core, which can have no others: it has what was
/// asked to be avoided.
fn features_of(features: &[core::RoadFeature]) -> HashSet<RoadFeature> {
    let all = [RoadFeature::Toll, RoadFeature::Ferry, RoadFeature::Unpaved];
    let given = |f: &RoadFeature| features.contains(&(*f).into());
    all.into_iter().filter(given).collect()
}

/// Options of `Network.route`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RouteOptions {
    /// The longest drive, in minutes, from 1 to 10,080 (a week, the default,
    /// which cuts no route). A longer one is the error `NoRoute`. It is a
    /// limit for `Route.duration`, the time driven: the way between the two
    /// points and their streets does not count.
    #[uniffi(default = 10080)]
    pub maximum_minutes: u32,
    /// What the route is to keep off, on a network built with
    /// `--road-features`; on another anything here is the error
    /// `NoRoadFeatures`.
    ///
    /// It is a ban, however much longer the way is, with three exceptions.
    /// The streets that the two points are on may have any of it. A point
    /// may have nothing else around it, as a farm on an unpaved road has: the
    /// car then takes the fastest way out to the rest of the streets, by no
    /// ferry that is to be avoided, and the ban holds from there on; the same
    /// goes, backwards, for the destination. And when there is still no route,
    /// as few of them as possible are given up, tolls before ferries and
    /// ferries before unpaved streets: `Route.notAvoided` says which.
    /// A destination on a one-way street meets the nearest street with two
    /// ways instead only when no route gets to its own, whatever is given up.
    #[uniffi(default)]
    pub avoid: HashSet<RoadFeature>,
}

impl Default for RouteOptions {
    fn default() -> Self {
        RouteOptions {
            maximum_minutes: MOST_MINUTES,
            avoid: HashSet::new(),
        }
    }
}

/// Options of `Network.matchTrace`.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MatchOptions {
    /// Metres between a point and the streets it may be on, at most 1,000.
    #[uniffi(default = 50.0)]
    pub radius: f64,
    /// How far the points are from where the car was, metres: their standard
    /// deviation, at most 1,000. The radius should be four times this or
    /// more.
    #[uniffi(default = 10.0)]
    pub accuracy: f64,
    /// Whether to fill in the maneuvers of each stretch, on a network with
    /// the names of the streets.
    #[uniffi(default = false)]
    pub maneuvers: bool,
}

impl Default for MatchOptions {
    fn default() -> Self {
        let p = core::MatchParams::default();
        MatchOptions {
            radius: p.radius,
            accuracy: p.gps_accuracy,
            maneuvers: p.directions,
        }
    }
}

/// What happens at a maneuver. `word()` gives the one OSRM uses for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ManeuverType {
    /// The start, where the origin meets the street.
    Depart,
    /// The end, where the destination meets the street.
    Arrive,
    /// A turn onto another street.
    Turn,
    /// A turn that stays on the same street; a U-turn along it too.
    Continue,
    /// The street changes its name, with nothing else to do.
    NewName,
    /// A ramp joins a motorway or trunk road, or another road becomes part
    /// of it.
    Merge,
    /// Onto a ramp of a motorway or trunk road.
    OnRamp,
    /// Off a motorway or trunk road by a ramp.
    OffRamp,
    /// The road splits in two, neither of which is straight on.
    Fork,
    /// The road ends at another, to the left and to the right.
    EndOfRoad,
    /// Into a roundabout; `exit` says where to leave it.
    Roundabout,
    /// Out of a roundabout.
    ExitRoundabout,
    /// One that this version of the package has no name for.
    Other,
}

/// The core's types and those of Swift.
const TYPES: [(core::ManeuverType, ManeuverType); 12] = [
    (core::ManeuverType::Depart, ManeuverType::Depart),
    (core::ManeuverType::Arrive, ManeuverType::Arrive),
    (core::ManeuverType::Turn, ManeuverType::Turn),
    (core::ManeuverType::Continue, ManeuverType::Continue),
    (core::ManeuverType::NewName, ManeuverType::NewName),
    (core::ManeuverType::Merge, ManeuverType::Merge),
    (core::ManeuverType::OnRamp, ManeuverType::OnRamp),
    (core::ManeuverType::OffRamp, ManeuverType::OffRamp),
    (core::ManeuverType::Fork, ManeuverType::Fork),
    (core::ManeuverType::EndOfRoad, ManeuverType::EndOfRoad),
    (core::ManeuverType::Roundabout, ManeuverType::Roundabout),
    (
        core::ManeuverType::ExitRoundabout,
        ManeuverType::ExitRoundabout,
    ),
];

impl From<core::ManeuverType> for ManeuverType {
    fn from(t: core::ManeuverType) -> ManeuverType {
        // the core's list may grow
        let known = TYPES.iter().find(|k| k.0 == t);
        known.map_or(ManeuverType::Other, |k| k.1)
    }
}

#[uniffi::export]
impl ManeuverType {
    /// The word of the route steps of OSRM: `"turn"`, `"new name"`, `"end of
    /// road"`...
    pub fn word(&self) -> String {
        let known = TYPES.iter().find(|k| k.1 == *self);
        known.map_or("other", |k| k.0.name()).to_string()
    }
}

/// Which way a maneuver goes. `word()` gives the one OSRM uses for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ManeuverModifier {
    Uturn,
    SharpRight,
    Right,
    SlightRight,
    Straight,
    SlightLeft,
    Left,
    SharpLeft,
}

impl From<core::ManeuverModifier> for ManeuverModifier {
    fn from(m: core::ManeuverModifier) -> ManeuverModifier {
        use core::ManeuverModifier as Core;
        match m {
            Core::Uturn => ManeuverModifier::Uturn,
            Core::SharpRight => ManeuverModifier::SharpRight,
            Core::Right => ManeuverModifier::Right,
            Core::SlightRight => ManeuverModifier::SlightRight,
            Core::Straight => ManeuverModifier::Straight,
            Core::SlightLeft => ManeuverModifier::SlightLeft,
            Core::Left => ManeuverModifier::Left,
            Core::SharpLeft => ManeuverModifier::SharpLeft,
        }
    }
}

#[uniffi::export]
impl ManeuverModifier {
    /// The word of the route steps of OSRM: `"uturn"`, `"sharp right"`,
    /// `"slight left"`...
    pub fn word(&self) -> String {
        let mut all = core::ManeuverModifier::ALL.iter();
        let same = all.find(|&&m| ManeuverModifier::from(m) == *self);
        same.map_or("", |m| m.name()).to_string()
    }
}

/// One thing a driver is told on the way.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Maneuver {
    /// What happens.
    pub r#type: ManeuverType,
    /// Which way; `nil` at the two ends of a route.
    pub modifier: Option<ManeuverModifier>,
    /// Of a roundabout: the number of the exit to take, from 1.
    pub exit: Option<u32>,
    /// The name of the street after the maneuver, as OpenStreetMap has it;
    /// for a roundabout, of the street taken out of it.
    pub name: Option<String>,
    /// The number of that road.
    pub r#ref: Option<String>,
    /// Where it leads, by its signs.
    pub destination: Option<String>,
    /// The numbers of the roads it leads to.
    pub destination_ref: Option<String>,
    /// The number of the junction or of the motorway exit.
    pub junction_ref: Option<String>,
    /// Metres driven from this maneuver to the next, whole; 0 for the last.
    pub distance: f64,
    /// Seconds driven from this maneuver to the next, whole; 0 for the last.
    pub duration: f64,
    /// Metres of that distance with a toll, whole; `nil` on a network built without
    /// `--road-features`, as the two that follow.
    pub toll_distance: Option<f64>,
    /// Metres of it on a ferry, whole.
    pub ferry_distance: Option<f64>,
    /// Metres of it unpaved, whole.
    pub unpaved_distance: Option<f64>,
    /// The bearing the junction is reached by, degrees from north; `nil` at
    /// the start.
    pub bearing_before: Option<f64>,
    /// The bearing it is left by; `nil` at the end.
    pub bearing_after: Option<f64>,
    /// Where it happens.
    pub place: Coordinate,
    /// The element of the line that is this place: the way to the next
    /// maneuver is the line from here to the `lineIndex` of that one.
    pub line_index: u32,
}

/// The maneuvers of a trip, and its line, made of theirs.
fn told(rows: Vec<core::Maneuver>) -> (Vec<Maneuver>, Vec<Coordinate>) {
    let mut line: Vec<[f64; 2]> = Vec::new();
    let mut out = Vec::with_capacity(rows.len());
    for m in rows {
        // each line starts where the one before it ends
        let mut start = None;
        for &point in &m.geometry {
            if line.last() != Some(&point) {
                line.push(point);
            }
            start = start.or(Some(line.len() - 1));
        }
        out.push(Maneuver {
            r#type: m.r#type.into(),
            modifier: m.modifier.map(ManeuverModifier::from),
            exit: m.exit,
            name: m.name,
            r#ref: m.r#ref,
            destination: m.destination,
            destination_ref: m.destination_ref,
            junction_ref: m.junction_ref,
            distance: f64::from(m.distance),
            duration: f64::from(m.duration),
            toll_distance: m.toll_distance.map(f64::from),
            ferry_distance: m.ferry_distance.map(f64::from),
            unpaved_distance: m.unpaved_distance.map(f64::from),
            bearing_before: m.bearing_before.map(f64::from),
            bearing_after: m.bearing_after.map(f64::from),
            place: Coordinate::of([m.lon, m.lat]),
            line_index: start.unwrap_or(0) as u32,
        });
    }
    (out, line_of(&line))
}

/// The fastest way by car between two points.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Route {
    /// Seconds driven, whole, at the speeds of the network, without traffic:
    /// those of the maneuvers. The way between the two points and their
    /// streets is not in them, nor is it in the metres.
    pub duration: f64,
    /// Metres driven, whole.
    pub distance: f64,
    /// Metres of them with a toll, whole; `nil` on a network built without
    /// `--road-features`, as the two that follow.
    pub toll_distance: Option<f64>,
    /// Metres of them on a ferry, whole.
    pub ferry_distance: Option<f64>,
    /// Metres of them unpaved, whole.
    pub unpaved_distance: Option<f64>,
    /// What the options asked to keep off and the route could not, which no
    /// other can: empty when the ban held. What a route has because there is
    /// nothing else around one of its ends is in the metres alone.
    pub not_avoided: HashSet<RoadFeature>,
    /// The line driven, from the place where the origin meets the street to
    /// the one where the destination does.
    pub line: Vec<Coordinate>,
    /// What the driver is told, from `depart` to `arrive`.
    pub maneuvers: Vec<Maneuver>,
}

impl Route {
    pub(crate) fn of(rows: Vec<core::Maneuver>) -> Route {
        // the same in every row
        let not_avoided = rows.first().map_or(&[][..], |m| &m.not_avoided);
        let not_avoided = features_of(not_avoided);
        let (maneuvers, line) = told(rows);
        let metres = |of: fn(&Maneuver) -> Option<f64>| maneuvers.iter().map(of).sum();
        Route {
            duration: maneuvers.iter().map(|m| m.duration).sum(),
            distance: maneuvers.iter().map(|m| m.distance).sum(),
            toll_distance: metres(|m| m.toll_distance),
            ferry_distance: metres(|m| m.ferry_distance),
            unpaved_distance: metres(|m| m.unpaved_distance),
            not_avoided,
            line,
            maneuvers,
        }
    }
}

/// A trace matched to the streets.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MatchedTrace {
    /// The parts of the trace, in order: those along the streets and the
    /// gaps between them. A trace on no street is one gap, not an error.
    pub stretches: Vec<MatchedStretch>,
    /// One for each point of the trace, in order.
    pub points: Vec<MatchedPoint>,
}

/// A part of a trace: along the streets, or a gap.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MatchedStretch {
    /// Whether it is along the streets; else it is a gap, where the line is
    /// that of the trace.
    pub matched: bool,
    /// The first and the last point of the trace on it, by their place in
    /// the array given. A gap starts at the last point of the stretch before
    /// it and ends at the first of the one after it.
    pub first_point: u32,
    pub last_point: u32,
    /// Metres, whole: driven, or of the line of a gap.
    pub distance: f64,
    /// Seconds, whole, that the drive takes at the speeds of the network (the
    /// times of the trace are not used); `nil` for a gap.
    pub duration: Option<f64>,
    /// The line driven, or that of the trace in a gap.
    pub line: Vec<Coordinate>,
    /// What a driver is told along it, from `depart` to `arrive`, when the
    /// options ask for it; empty for a gap.
    pub maneuvers: Vec<Maneuver>,
}

/// A point of a trace and its place on the streets.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MatchedPoint {
    /// Which of the stretches it is on, by its place in the array.
    pub stretch: u32,
    /// Its place on the street; `nil` in a gap, as what follows.
    pub place: Option<Coordinate>,
    /// Metres from the point to that place.
    pub distance: Option<f64>,
    /// The OpenStreetMap way the street is part of.
    pub osm_id: Option<i64>,
}

impl MatchedTrace {
    pub(crate) fn of(trace: core::MatchedTrace) -> MatchedTrace {
        let stretch = |s: core::MatchedStretch| {
            // the same line, but the maneuvers have their place on this one
            let (maneuvers, line) = match s.maneuvers.is_empty() {
                true => (Vec::new(), line_of(&s.geometry)),
                false => told(s.maneuvers),
            };
            MatchedStretch {
                matched: s.matched,
                first_point: s.first_point - 1,
                last_point: s.last_point - 1,
                distance: f64::from(s.distance),
                duration: s.duration.map(f64::from),
                line,
                maneuvers,
            }
        };
        let point = |p: core::MatchedPoint| MatchedPoint {
            stretch: p.stretch - 1,
            place: p
                .matched_lon
                .zip(p.matched_lat)
                .map(|(lon, lat)| Coordinate::of([lon, lat])),
            distance: p.distance,
            osm_id: p.osm_id,
        };
        MatchedTrace {
            stretches: trace.stretches.into_iter().map(stretch).collect(),
            points: trace.points.into_iter().map(point).collect(),
        }
    }
}

/// A place on a street.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct StreetPosition {
    /// The place on the street.
    pub place: Coordinate,
    /// Metres from the point to it.
    pub distance: f64,
    /// The name of the street, as OpenStreetMap has it.
    pub name: Option<String>,
    /// The number of the road.
    pub r#ref: Option<String>,
    /// The bearing of the street at the place, degrees from north: of its two
    /// directions, the one nearest to the bearing given.
    pub bearing: f64,
    /// Whether a bearing was given and this is the only direction of the
    /// street that agrees with it: a route with the same bearing sets off
    /// this way.
    pub bearing_agrees: bool,
    /// The OpenStreetMap way the street is part of.
    pub osm_id: i64,
}

impl From<core::StreetPosition> for StreetPosition {
    fn from(p: core::StreetPosition) -> StreetPosition {
        StreetPosition {
            place: Coordinate::of([p.lon, p.lat]),
            distance: p.distance_m,
            name: p.name,
            r#ref: p.r#ref,
            bearing: p.bearing,
            bearing_agrees: p.bearing_agrees,
            osm_id: p.osm_id,
        }
    }
}

/// The box a network is in, degrees.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Bounds {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

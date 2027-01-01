//! Driving directions: what a driver is told along a car path, one row per
//! maneuver ([`driving_directions`](crate::driving_directions)).
//!
//! The path ([`path`]) is found as the car leg of `detailed_itineraries()`
//! is, and taken from the states of its search, but its ends may be on
//! one-way streets ([`crate::itinerary::Drive`]). Each junction on it is looked at on
//! its own ([`junction`], [`classify`]), then those close to each other
//! together, and the names of the streets last ([`collapse`]). The angles
//! and lengths that decide are in [`thresholds`]. [`osrm`] writes the
//! maneuvers of a pair as an answer of OSRM's route service.

mod classify;
mod collapse;
mod junction;
pub(crate) mod osrm;
pub(crate) mod path;
#[cfg(test)]
pub(crate) mod tests;
mod thresholds;

use crate::itinerary::geom::{java_round, without_repeats, Line};
use crate::itinerary::via::ViaOrders;
use crate::itinerary::{direct_way, wkt, Drive, ItineraryParams, NeedsSearch};
use crate::street::features::{self, FERRY, TOLL, UNPAVED};
use crate::street::geom::{brads_to_degrees, first_last_angles, radians_to_brads};
use crate::street::{Bearing, Mode, RoadFeature, StreetNetwork};
use crate::{CancelToken, RouteError};
use classify::Told;
use junction::{compass, Streets};
use path::StreetPath;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Parameters of [`driving_directions`](crate::driving_directions), with
/// the meaning and the defaults they have in
/// [`ItineraryParams`](crate::ItineraryParams). Fill it in by changing the
/// fields of [`DrivingParams::default()`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DrivingParams {
    /// Departure, seconds after midnight (default 0). The times of a car do
    /// not depend on it: it is checked and changes nothing else.
    pub departure_time: i32,
    /// Longest drive in minutes (default 120).
    pub max_car_time: i32,
    /// Trip limit in whole minutes (default 120); the lower of the two
    /// limits counts. Both are of the time driven, the sum of the
    /// [`Maneuver::duration`] of the pair, which may be as long as the limit
    /// and no longer. Those of [`ItineraryParams`](crate::ItineraryParams)
    /// are of the time from point to point.
    pub max_trip_duration: i32,
    /// Walking speed, km/h (default 3.6), of the stretches between the
    /// points and the streets, which count for no distance, no duration and
    /// no limit. It is checked, and changes neither the pairs that have a trip
    /// nor the seconds of one; of ways that take the same seconds, a network
    /// with the car hierarchy may give another.
    pub walk_speed: f64,
    /// The bearing the car has at each origin, one element per origin (`None`
    /// for one that is not known), or empty, the default, for none of them.
    ///
    /// A car with a bearing is one that moves. The point meets the street
    /// that suits its place and its bearing best, which may be a motorway or
    /// a tunnel, and not the nearest one
    /// ([`snap_to_street`](crate::snap_to_street) has the rule, and says
    /// where); a junction, which a car without a bearing leaves by any street,
    /// is left along that one. Of the two directions of the street the trip
    /// starts along the one whose bearing there is within the tolerance of
    /// that of the car (see [`Bearing`]); when neither is, or both are, it
    /// starts along either, as without a bearing. On a one-way street it
    /// starts in the direction of the street, whatever the bearing. Going back
    /// is then a turn at the next junction, with the cost of one, so that a
    /// destination just behind the car is reached by going round or by a
    /// U-turn there.
    pub bearings: Vec<Option<Bearing>>,
    /// What the trips are to keep off (default nothing): tolls, ferries,
    /// unpaved streets, or any of them together, on a network built with
    /// [`BuildOptions::road_features`](crate::BuildOptions::road_features);
    /// an error on another.
    ///
    /// It is a ban, and not a matter of how much longer the trip may be: no
    /// street with one of the features is entered, whatever the seconds.
    /// There are three exceptions.
    ///
    /// - *The streets that the two points are on* may have any of them. (An
    ///   origin at a junction, which the car leaves by any street
    ///   ([`driving_directions`](crate::driving_directions)), is on none of
    ///   those that meet there, so that it starts along one to avoid only
    ///   when no other way leads from there to a large part of the streets.)
    /// - *The way out of where a point is.* Some points have only streets of
    ///   the kind to avoid around them, as a farm on an unpaved road has.
    ///   Take the streets that are left without what is avoided. A part of
    ///   them is large when it has 1,000 street edges or more, each direction
    ///   of a street being one, and when a car gets from any of its
    ///   junctions to any other and back (on a network where no part has as
    ///   many, the one that has the most). When no trip keeps the ban all
    ///   the way, and the origin cannot get to a large part without breaking
    ///   it, the car first takes the fastest way from the origin to the end
    ///   of any street of a large part, over streets of every kind but
    ///   ferries that are to be avoided. From there on the ban holds. The
    ///   same goes, backwards, for a destination that no large part can get
    ///   to. Should the fastest way between the two points, over the streets
    ///   those ways may use, take no longer than both together, the trip
    ///   goes that way instead.
    /// - *What cannot be avoided.* When there is still no trip within the
    ///   limits, as few of the features as possible are given up: one, then
    ///   two, then all. Of as many, tolls are given up before ferries, and
    ///   ferries before unpaved streets, and the first trip found is the
    ///   answer. [`Maneuver::not_avoided`] says what was given up.
    ///
    /// A destination on a one-way street is on that street in all of this. It
    /// is only when no trip gets there within the limits, whatever is given
    /// up, that it is looked for on the nearest street with two ways (see
    /// [`driving_directions`](crate::driving_directions)), in the same order.
    ///
    /// The metres of each that the trip has are in
    /// [`Maneuver::toll_distance`], [`Maneuver::ferry_distance`] and
    /// [`Maneuver::unpaved_distance`], those of the first two exceptions
    /// too.
    ///
    /// On a network without a car hierarchy a trip that keeps off something
    /// may look at all of the network, and more than once when something is
    /// given up.
    pub avoid: Vec<RoadFeature>,
    /// Take the trips from the car hierarchy of the network
    /// ([`BuildOptions::car_hierarchy`](crate::BuildOptions::car_hierarchy))
    /// or not at all (default false): an error, instead of the search that
    /// gives the same seconds, on a network without one, and with a
    /// scenario, which needs a network of its own. The memory of the call
    /// then grows with the trips and not with the network, whatever the
    /// points are (see [`driving_directions`](crate::driving_directions)).
    pub hierarchy_only: bool,
    /// Car speeds changed for this call (see [`Scenario`](crate::Scenario));
    /// the default changes nothing.
    pub scenario: crate::Scenario,
    /// Leave [`Maneuver::geometry`] empty (default false).
    pub drop_geometry: bool,
    /// Worker threads; 0 means all cores.
    pub n_threads: usize,
    /// Stops the computation when cancelled.
    pub cancel: CancelToken,
}

impl Default for DrivingParams {
    fn default() -> Self {
        let p = ItineraryParams::default();
        DrivingParams {
            departure_time: p.departure_time,
            max_car_time: p.max_car_time,
            max_trip_duration: p.max_trip_duration,
            walk_speed: p.walk_speed,
            bearings: Vec::new(),
            avoid: Vec::new(),
            hierarchy_only: false,
            scenario: p.scenario,
            drop_geometry: false,
            n_threads: p.n_threads,
            cancel: p.cancel,
        }
    }
}

impl DrivingParams {
    /// The parameters of the car itineraries the directions are of.
    fn itinerary(&self) -> ItineraryParams {
        ItineraryParams {
            mode: Mode::Car,
            departure_time: self.departure_time,
            max_car_time: self.max_car_time,
            max_trip_duration: self.max_trip_duration,
            walk_speed: self.walk_speed,
            scenario: self.scenario.clone(),
            avoid: self.avoid.clone(),
            n_threads: self.n_threads,
            cancel: self.cancel.clone(),
            ..ItineraryParams::default()
        }
    }

    /// Check what the itineraries do not have.
    fn check(&self, n_origins: usize) -> Result<(), RouteError> {
        let n = self.bearings.len();
        if n != 0 && n != n_origins {
            return Err(RouteError::Invalid(format!(
                "bearings must have one element per origin, or none: {n} bearings, {n_origins} \
                 origins"
            )));
        }
        for (i, bearing) in self.bearings.iter().enumerate() {
            if let Some(Err(why)) = bearing.map(|b| b.check()) {
                let i = i + 1;
                return Err(RouteError::Invalid(format!("bearings: origin {i}: {why}")));
            }
        }
        Ok(())
    }

    /// An error when the trips are to be of the hierarchy alone and there
    /// is none for them. Before anything the size of the network is made.
    fn check_hierarchy(&self, net: &StreetNetwork) -> Result<(), RouteError> {
        let why = if !self.hierarchy_only {
            return Ok(());
        } else if net.car_hierarchy.is_none() {
            "this network was built without a car hierarchy: build it with car_hierarchy"
        } else if !self.scenario.is_unchanged() {
            "a scenario needs a network of its own: leave it out"
        } else {
            return Ok(());
        };
        Err(RouteError::Invalid(format!("hierarchy_only: {why}")))
    }
}

/// What happens at a [`Maneuver`]. The words of [`name`](Self::name), and
/// those of [`ManeuverModifier`], are the ones of the route steps of OSRM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ManeuverType {
    /// The start of the trip, where the origin meets the street.
    Depart,
    /// The end of the trip, where the destination meets the street.
    Arrive,
    /// A turn onto another street.
    Turn,
    /// A turn that stays on the same street, by its name or number; a
    /// U-turn back along it too.
    Continue,
    /// The street changes its name, and its number if it has one, with
    /// nothing else to do.
    NewName,
    /// A ramp joins a motorway or trunk road, or another road becomes part
    /// of it.
    Merge,
    /// Onto a ramp of a motorway or trunk road from a street that is
    /// neither.
    OnRamp,
    /// Off a motorway or trunk road by a ramp.
    OffRamp,
    /// The road splits in two, neither of which is the way straight on.
    Fork,
    /// The road ends at another, to the left and to the right.
    EndOfRoad,
    /// Into a roundabout; [`Maneuver::exit`] says where to leave it.
    Roundabout,
    /// Out of a roundabout.
    ExitRoundabout,
}

impl ManeuverType {
    /// Every type, in this order.
    pub const ALL: &'static [ManeuverType] = &[
        ManeuverType::Depart,
        ManeuverType::Arrive,
        ManeuverType::Turn,
        ManeuverType::Continue,
        ManeuverType::NewName,
        ManeuverType::Merge,
        ManeuverType::OnRamp,
        ManeuverType::OffRamp,
        ManeuverType::Fork,
        ManeuverType::EndOfRoad,
        ManeuverType::Roundabout,
        ManeuverType::ExitRoundabout,
    ];

    /// `"depart"`, `"arrive"`, `"turn"`, `"continue"`, `"new name"`,
    /// `"merge"`, `"on ramp"`, `"off ramp"`, `"fork"`, `"end of road"`,
    /// `"roundabout"` or `"exit roundabout"`.
    pub fn name(self) -> &'static str {
        match self {
            ManeuverType::Depart => "depart",
            ManeuverType::Arrive => "arrive",
            ManeuverType::Turn => "turn",
            ManeuverType::Continue => "continue",
            ManeuverType::NewName => "new name",
            ManeuverType::Merge => "merge",
            ManeuverType::OnRamp => "on ramp",
            ManeuverType::OffRamp => "off ramp",
            ManeuverType::Fork => "fork",
            ManeuverType::EndOfRoad => "end of road",
            ManeuverType::Roundabout => "roundabout",
            ManeuverType::ExitRoundabout => "exit roundabout",
        }
    }
}

/// Which way a [`Maneuver`] goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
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

impl ManeuverModifier {
    /// Every modifier, in this order.
    pub const ALL: &'static [ManeuverModifier] = &[
        ManeuverModifier::Uturn,
        ManeuverModifier::SharpRight,
        ManeuverModifier::Right,
        ManeuverModifier::SlightRight,
        ManeuverModifier::Straight,
        ManeuverModifier::SlightLeft,
        ManeuverModifier::Left,
        ManeuverModifier::SharpLeft,
    ];

    /// `"uturn"`, `"sharp right"`, `"right"`, `"slight right"`,
    /// `"straight"`, `"slight left"`, `"left"` or `"sharp left"`.
    pub fn name(self) -> &'static str {
        match self {
            ManeuverModifier::Uturn => "uturn",
            ManeuverModifier::SharpRight => "sharp right",
            ManeuverModifier::Right => "right",
            ManeuverModifier::SlightRight => "slight right",
            ManeuverModifier::Straight => "straight",
            ManeuverModifier::SlightLeft => "slight left",
            ManeuverModifier::Left => "left",
            ManeuverModifier::SharpLeft => "sharp left",
        }
    }
}

/// One maneuver of the directions between a pair of points: one row of the
/// table of [`driving_directions`](crate::driving_directions).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Maneuver {
    /// The pair (index into the origins and destinations given).
    pub pair: usize,
    /// The number of the maneuver within its pair, from 1.
    pub step: u32,
    /// What happens.
    pub r#type: ManeuverType,
    /// Which way: the turn at the junction, and for a roundabout the turn
    /// into it or out of it. A `merge` says to which side the car moves,
    /// a `fork` which of the two ways it takes. `None` at the two ends.
    pub modifier: Option<ManeuverModifier>,
    /// Of a `roundabout`: the number of the exit taken, counted from the
    /// entry over the junctions where a car may leave the ring. Those where
    /// only service ways (`highway=service`) leave it are not counted when
    /// passed; the exit taken is, whatever it is. `None` for any other
    /// maneuver, and for a trip that ends on the ring.
    pub exit: Option<u32>,
    /// `name` of the street after the maneuver; for a roundabout, of the
    /// street taken out of it. As OpenStreetMap tags it, as the four that
    /// follow; `None` for a street without one.
    pub name: Option<String>,
    /// `ref` of that street, the number of the road.
    pub r#ref: Option<String>,
    /// Where that street leads, in the direction taken (`destination`, and
    /// `destination:forward` or `destination:backward`), the numbers of the
    /// roads it leads to (`destination:ref`) and the number of the exit
    /// (`junction:ref`).
    pub destination: Option<String>,
    #[allow(missing_docs)]
    pub destination_ref: Option<String>,
    #[allow(missing_docs)]
    pub junction_ref: Option<String>,
    /// Metres driven from this maneuver to the next, the length of
    /// [`geometry`](Self::geometry); 0 for the last. Those between the
    /// points and the streets are not counted. The metres from the start are
    /// what is rounded, so that the values of a pair add up to the whole
    /// length driven, rounded.
    pub distance: i32,
    /// Seconds driven from this maneuver to the next, the turn at this one
    /// included; 0 for the last. Those between the points and the streets are
    /// not counted, as their metres are not.
    pub duration: i32,
    /// Of the metres of [`distance`](Self::distance), those on streets with
    /// a toll, on ferries and on unpaved streets (a street may be more than
    /// one of them). `None` on a network built without
    /// [`BuildOptions::road_features`](crate::BuildOptions::road_features).
    pub toll_distance: Option<i32>,
    #[allow(missing_docs)]
    pub ferry_distance: Option<i32>,
    #[allow(missing_docs)]
    pub unpaved_distance: Option<i32>,
    /// What the trip was to keep off ([`DrivingParams::avoid`]) and could
    /// not, in the order of [`RoadFeature::ALL`]: the features given up that
    /// it has some metres of. The same in every maneuver of a pair; empty
    /// when all was kept, whatever the ways out of where the two points are
    /// have of it.
    pub not_avoided: Vec<RoadFeature>,
    /// The bearing the junction is reached by and the one it is left by,
    /// degrees from north, 0 to 359. `None` before the first maneuver and
    /// after the last. Where two junctions make one maneuver, they are those
    /// before the first and after the second.
    pub bearing_before: Option<i32>,
    #[allow(missing_docs)]
    pub bearing_after: Option<i32>,
    /// Where it happens, degrees: a junction, or for the first and the last
    /// maneuver the place where the point meets the street.
    pub lon: f64,
    #[allow(missing_docs)]
    pub lat: f64,
    /// The line driven from this maneuver to the next as `(lon, lat)`
    /// degrees, two equal points for the last; empty with
    /// [`DrivingParams::drop_geometry`].
    pub geometry: Vec<[f64; 2]>,
    /// The streets that meet where it happens.
    pub junction: ManeuverJunction,
}

/// The streets a car may use, one way or the other, that meet where a
/// [`Maneuver`] happens (its first junction, when it takes in two), in the
/// order of their bearings. At the two ends of a trip there is only the
/// street followed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ManeuverJunction {
    /// The bearing each street leaves the junction by, degrees from north, 0
    /// to 359, ascending.
    pub bearings: Vec<i32>,
    /// Whether a car that comes by the street of [`from`](Self::from) may
    /// go into each: open to cars that way, not forbidden by a turn
    /// restriction from that street over this junction alone, and not the
    /// way back, unless that is the way taken.
    pub entry: Vec<bool>,
    /// The street the car comes by: its place in the two lists. `None`
    /// where the trip starts.
    pub from: Option<usize>,
    /// The street the car leaves by. `None` where the trip ends.
    pub to: Option<usize>,
}

/// The work of [`crate::driving_directions`].
pub(crate) fn driving_directions(
    net: &StreetNetwork,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &DrivingParams,
) -> Result<Vec<Vec<Maneuver>>, RouteError> {
    let ip = p.itinerary();
    ip.check().map_err(RouteError::Invalid)?;
    if origins.len() != destinations.len() {
        return Err(RouteError::Invalid(format!(
            "origins and destinations must pair up: {} origins, {} destinations",
            origins.len(),
            destinations.len()
        )));
    }
    p.check(origins.len())?;
    check_names(net)?;
    features::banned(net, &p.avoid)?;
    p.check_hierarchy(net)?;
    let scen = crate::street::scenario::scenario_network(net, &p.scenario, true)?;
    let net = scen.as_ref().unwrap_or(net);
    let streets = Streets::new(net).expect("a scenario keeps the names");
    let n = origins.len();
    let next = AtomicUsize::new(0);
    let threads = crate::street::router::worker_threads(p.n_threads, n);
    let cancel = &p.cancel;
    type Chunk = Result<Vec<(usize, Vec<Maneuver>)>, NeedsSearch>;
    let chunks: Vec<Chunk> = crate::sys::scoped(0..threads, |_| {
        let mut out = Vec::new();
        let mut scratch = Vec::new();
        while !cancel.is_cancelled() {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                break;
            }
            let drive = Drive {
                bearing: p.bearings.get(i).copied().flatten(),
                search: !p.hierarchy_only,
            };
            let path = car_path(net, &ip, origins[i], destinations[i], &mut scratch, drive)?;
            let rows = path.map_or_else(Vec::new, |(path, given_up)| {
                let told = maneuvers(&streets, &path);
                table(&streets, &path, &told, (i, given_up), p.drop_geometry)
            });
            out.push((i, rows));
        }
        Ok(out)
    });
    cancel.check()?;
    let mut pairs = vec![Vec::new(); n];
    for chunk in chunks {
        let chunk = chunk.map_err(|NeedsSearch| {
            RouteError::Invalid(
                "hierarchy_only: the car hierarchy of this network gives a trip that its streets \
                 do not allow, so the file it was read from is damaged (Network::verify checks \
                 one)"
                    .into(),
            )
        })?;
        for (i, rows) in chunk {
            pairs[i] = rows;
        }
    }
    Ok(pairs)
}

/// An error on a network without street names.
pub(crate) fn check_names(net: &StreetNetwork) -> Result<(), RouteError> {
    if net.names.is_none() {
        return Err(RouteError::Invalid(
            "driving directions need the names and classes of the streets, and this network was \
             built without them: build it with street_names"
                .into(),
        ));
    }
    Ok(())
}

/// The directions along a path, whatever it came from, as those of pair
/// `pair`; `None` on a network without street names.
pub(crate) fn directions_along(
    net: &StreetNetwork,
    path: &StreetPath,
    pair: usize,
    drop_geometry: bool,
) -> Option<Vec<Maneuver>> {
    let streets = Streets::new(net)?;
    let told = maneuvers(&streets, path);
    Some(table(&streets, path, &told, (pair, 0), drop_geometry))
}

/// The path of a car from `o` to `d`, and the marks that it gave up keeping
/// off; `None` when there is no trip.
fn car_path(
    net: &StreetNetwork,
    p: &ItineraryParams,
    o: (f64, f64),
    d: (f64, f64),
    scratch: &mut Vec<u32>,
    drive: Drive,
) -> Result<Option<(StreetPath, u8)>, NeedsSearch> {
    if ![o.0, o.1, d.0, d.1].iter().all(|v| v.is_finite()) {
        return Ok(None);
    }
    let via = &mut ViaOrders::default();
    let way = direct_way(net, p, o, d, scratch, via, Some(drive))?;
    Ok(way.map(|w| (StreetPath::of(&w), w.given_up)))
}

/// The maneuvers of the path, its two ends included. Those between are of
/// the steps driven alone, and so are the streets of the two ends.
fn maneuvers(streets: &Streets, path: &StreetPath) -> Vec<Told> {
    let end = |kind, at, street| Told {
        kind,
        modifier: None,
        exit: None,
        at,
        onto: street,
        named: street,
    };
    let driven = path.driven(thresholds::AT_END_MM);
    let part = StreetPath {
        steps: path.steps[driven.clone()].to_vec(),
        ..path.clone()
    };
    let told = classify::maneuvers(streets, &part);
    let told = collapse::junctions(streets, &part, told);
    let told = collapse::new_names(streets, &part, told);
    let mut out = vec![end(ManeuverType::Depart, 0, driven.start)];
    out.extend(told.into_iter().map(|t| Told {
        at: driven.start + t.at,
        onto: driven.start + t.onto,
        named: driven.start + t.named,
        ..t
    }));
    out.push(end(ManeuverType::Arrive, path.steps.len(), driven.end - 1));
    out
}

/// The rows of the maneuvers `told` of a path, which gave up keeping off
/// some marks.
fn table(
    streets: &Streets,
    path: &StreetPath,
    told: &[Told],
    (pair, given_up): (usize, u8),
    drop_geometry: bool,
) -> Vec<Maneuver> {
    let net = streets.net;
    let n = path.steps.len();
    let lines: Vec<Line> = (0..n).map(|i| path.line(net, i)).collect();
    // metres rounded from the start, so that the differences add up
    let exact = path.progress(&lines);
    let progress: Vec<(i32, i64)> = exact.iter().map(|&(s, m)| (s, java_round(m))).collect();
    let marks: Vec<u8> = (0..n).map(|i| net.marks(path.edge(i))).collect();
    // the metres with a mark from one junction of the path to another, in
    // the same way, and never more than there are
    let marked = |mark: u8| {
        let mut sum = 0.0;
        let mut so_far = vec![0];
        for (i, marks) in marks.iter().enumerate() {
            if marks & mark != 0 {
                sum += exact[i + 1].1 - exact[i].1;
            }
            so_far.push(java_round(sum));
        }
        let marks = &marks;
        let all = progress.iter().map(|p| p.1).collect::<Vec<i64>>();
        move |from: usize, to: usize| {
            let metres = all[to] - all[from];
            match marks[from..to].iter().all(|m| m & mark != 0) {
                true => metres as i32,
                false => (so_far[to] - so_far[from]).min(metres) as i32,
            }
        }
    };
    let (toll, ferry, unpaved) = (marked(TOLL), marked(FERRY), marked(UNPAVED));
    let known = net.features.is_some();
    let used = marks.iter().zip(&path.steps).filter(|(_, s)| s.mm > 0);
    let used = used.fold(0, |all, (marks, _)| all | marks);
    let not_avoided = RoadFeature::of_marks(given_up & used);
    let owned = |t: Option<&str>| t.map(str::to_string);
    told.iter()
        .enumerate()
        .map(|(k, t)| {
            let to = told.get(k + 1).map_or(n, |t| t.at);
            let names = streets.names(path.edge(t.named));
            let before = (t.at > 0).then(|| {
                if t.at == n {
                    end_bearing(net, path.edge(t.onto), &lines[t.onto])
                } else {
                    compass(net.out_angle(path.edge(t.at - 1)))
                }
            });
            let after = (t.at < n).then(|| {
                if t.at == 0 {
                    start_bearing(net, path.edge(t.onto), &lines[t.onto])
                } else {
                    compass(net.in_angle(path.edge(t.onto)))
                }
            });
            let place = match lines.get(t.at) {
                Some(line) => line[0],
                None => lines[n - 1][lines[n - 1].len() - 1],
            };
            let [lon, lat] = place.map(wkt::ordinate_value);
            let mut line: Line = Vec::new();
            if !drop_geometry {
                line.push(place);
                for l in &lines[t.at..to] {
                    line.extend_from_slice(&l[1..]);
                }
                if t.at == n {
                    line.push(place);
                }
                line = without_repeats(&line);
                for x in line.iter_mut().flatten() {
                    *x = wkt::ordinate_value(*x);
                }
            }
            Maneuver {
                pair,
                step: k as u32 + 1,
                r#type: t.kind,
                modifier: t.modifier,
                exit: t.exit,
                name: owned(names.name),
                r#ref: owned(names.way_ref),
                destination: owned(names.destination),
                destination_ref: owned(names.destination_ref),
                junction_ref: owned(names.junction_ref),
                distance: (progress[to].1 - progress[t.at].1) as i32,
                duration: progress[to].0 - progress[t.at].0,
                toll_distance: known.then(|| toll(t.at, to)),
                ferry_distance: known.then(|| ferry(t.at, to)),
                unpaved_distance: known.then(|| unpaved(t.at, to)),
                not_avoided: not_avoided.clone(),
                bearing_before: before,
                bearing_after: after,
                lon,
                lat,
                geometry: line,
                junction: meeting(streets, path, t.at, before, after),
            }
        })
        .collect()
}

/// The bearings of a line at its two ends, degrees from north, as those of
/// the network's edges are worked out; `None` for a line of no length.
fn line_bearings(line: &[[f64; 2]]) -> Option<(i32, i32)> {
    if line.iter().all(|p| *p == line[0]) {
        return None;
    }
    let points: Vec<(f64, f64)> = line.iter().map(|&[lon, lat]| (lon, lat)).collect();
    let (first, last) = first_last_angles(&points);
    let degrees = |a| compass(brads_to_degrees(radians_to_brads(a)));
    Some((degrees(first), degrees(last)))
}

/// The bearing a path starts by, along the `line` driven of its edge `e`.
fn start_bearing(net: &StreetNetwork, e: usize, line: &[[f64; 2]]) -> i32 {
    line_bearings(line).map_or_else(|| compass(net.out_angle(e)), |b| b.0)
}

/// The bearing a path ends by, along the `line` driven of its edge `e`.
fn end_bearing(net: &StreetNetwork, e: usize, line: &[[f64; 2]]) -> i32 {
    line_bearings(line).map_or_else(|| compass(net.in_angle(e)), |b| b.1)
}

/// The streets that meet at junction `at` of the path, whose bearings at
/// its two ends are `before` and `after`.
fn meeting(
    streets: &Streets,
    path: &StreetPath,
    at: usize,
    before: Option<i32>,
    after: Option<i32>,
) -> ManeuverJunction {
    if at == 0 || at == path.steps.len() {
        let bearing = after.or(before.map(|b| compass(b + 180)));
        return ManeuverJunction {
            bearings: bearing.into_iter().collect(),
            entry: vec![true],
            from: before.map(|_| 0),
            to: after.map(|_| 0),
        };
    }
    let net = streets.net;
    let (a, b) = (path.edge(at - 1), path.edge(at));
    let mut ways: Vec<(i32, usize)> = net
        .out_edges(net.edge_to(a))
        .iter()
        .map(|&e| e as usize)
        .filter(|&e| streets.open_to_cars(e) || streets.open_to_cars(e ^ 1))
        .map(|e| (compass(net.in_angle(e)), e))
        .collect();
    ways.sort_unstable();
    let open: Vec<usize> = streets.alternatives(a, b).collect();
    let place = |e: usize| ways.iter().position(|w| w.1 == e);
    ManeuverJunction {
        bearings: ways.iter().map(|w| w.0).collect(),
        entry: ways
            .iter()
            .map(|w| w.1 == b || open.contains(&w.1))
            .collect(),
        from: place(a ^ 1),
        to: place(b),
    }
}

//! What a car sees at a vertex of its path: the angle of its way and the
//! other streets it could have taken.

use super::thresholds::AHEAD_MAX;
use crate::street::flags::{ALLOWS_CAR, LINK, ROUNDABOUT};
use crate::street::geom::{azimuth, FIXED_FACTOR};
use crate::street::names::EdgeNames;
use crate::street::StreetNetwork;

/// The street edges of a network with names, as the rules read them.
#[derive(Clone, Copy)]
pub(super) struct Streets<'a> {
    pub(super) net: &'a StreetNetwork,
    names: &'a crate::street::names::StreetNames,
}

/// A way on from a junction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WayOn {
    /// Degrees from straight on, -180 to 180, positive to the right.
    pub(super) angle: i32,
    /// See [`Streets::priority`].
    pub(super) priority: u8,
    /// Whether it is the street the car comes by ([`Streets::same_street`]).
    pub(super) same_street: bool,
    /// See [`Streets::is_link`].
    pub(super) is_link: bool,
}

impl WayOn {
    /// Whether it goes more or less straight on.
    pub(super) fn is_ahead(&self) -> bool {
        self.angle.abs() <= AHEAD_MAX
    }
}

/// The junction between two edges of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Junction {
    /// The way the path takes.
    pub(super) taken: WayOn,
    /// The other ways a car may take there ([`Streets::alternatives`]).
    pub(super) others: Vec<WayOn>,
}

/// An angle in degrees folded to -180..180 (180 for either).
pub(super) fn fold(angle: i32) -> i32 {
    let a = angle.rem_euclid(360);
    if a > 180 {
        a - 360
    } else {
        a
    }
}

/// A bearing as degrees from north, 0 to 359.
pub(super) fn compass(bearing: i32) -> i32 {
    bearing.rem_euclid(360)
}

impl<'a> Streets<'a> {
    /// `None` for a network without street names.
    pub(super) fn new(net: &'a StreetNetwork) -> Option<Streets<'a>> {
        let names = net.names.as_ref()?;
        Some(Streets { net, names })
    }

    pub(super) fn names(&self, e: usize) -> EdgeNames<'a> {
        self.names.edge(e)
    }

    /// Whether the edge is a ramp of a motorway or trunk road.
    pub(super) fn is_ramp(&self, e: usize) -> bool {
        matches!(self.names(e).highway, Some("motorway_link" | "trunk_link"))
    }

    /// Whether the edge is a lane between two roads, of any class: a
    /// `highway` that ends in `_link`, ramps and the slip lanes of streets.
    pub(super) fn is_link(&self, e: usize) -> bool {
        self.names(e).highway.is_some_and(|h| h.ends_with("_link"))
    }

    pub(super) fn is_ring(&self, e: usize) -> bool {
        self.net.edge_flags[e] & ROUNDABOUT != 0
    }

    /// Whether a driver counts edge `e`, met along a ring, as one of its
    /// exits: a street out of it, not a service way (a driveway, the way
    /// into a car park).
    pub(super) fn is_exit(&self, e: usize) -> bool {
        !self.is_ring(e) && self.names(e).highway != Some("service")
    }

    pub(super) fn is_unnamed(&self, e: usize) -> bool {
        let n = self.names(e);
        n.name.is_none() && n.way_ref.is_none()
    }

    /// The rank of a street by its `highway` tag, in half steps: a `_link`
    /// is half a step below its road.
    pub(super) fn priority(&self, e: usize) -> u8 {
        let highway = self.names(e).highway.unwrap_or("");
        let road = highway.strip_suffix("_link");
        let rank = match road.unwrap_or(highway) {
            "motorway" => 7,
            "trunk" => 6,
            "primary" => 5,
            "secondary" => 4,
            "tertiary" => 3,
            "unclassified" | "residential" => 2,
            _ => 1,
        };
        2 * rank - u8::from(road.is_some())
    }

    /// Whether the edge is of a motorway or trunk road, ramps apart.
    pub(super) fn is_expressway(&self, e: usize) -> bool {
        matches!(self.names(e).highway, Some("motorway" | "trunk"))
    }

    /// Whether two edges are of the same street: the same name, or a road
    /// number in common.
    pub(super) fn same_street(&self, a: usize, b: usize) -> bool {
        let (a, b) = (self.names(a), self.names(b));
        if a.name.is_some() && a.name == b.name {
            return true;
        }
        let (Some(a), Some(b)) = (a.way_ref, b.way_ref) else {
            return false;
        };
        let numbers = |r: &'a str| r.split(';').map(str::trim).filter(|n| !n.is_empty());
        numbers(a).any(|x| numbers(b).any(|y| x == y))
    }

    /// Whether a car may use the edge, which is a street (the connectors of
    /// transit stops and park-and-rides are not).
    pub(super) fn open_to_cars(&self, e: usize) -> bool {
        self.net.edge_flags[e] & (ALLOWS_CAR | LINK) == ALLOWS_CAR
    }

    /// Whether the turn restrictions from `a` over their one junction let a
    /// car go on by `b`.
    fn may_turn(&self, a: usize, b: usize) -> bool {
        self.net.restrictions_starting_at(a as u32).all(|r| {
            let r = self.net.restrictions.at(r as usize);
            !r.via_edges.is_empty() || (r.to_edge == b as u32) == r.only
        })
    }

    /// The edges a car that comes by `a` may take at its end but `taken`:
    /// open to cars, not the way back along `a`, not forbidden by a turn
    /// restriction from `a` onto them.
    pub(super) fn alternatives(&self, a: usize, taken: usize) -> impl Iterator<Item = usize> + '_ {
        self.net
            .out_edges(self.net.edge_to(a))
            .iter()
            .map(|&e| e as usize)
            .filter(move |&e| e != taken && e != a ^ 1 && self.open_to_cars(e))
            .filter(move |&e| self.may_turn(a, e))
    }

    /// Whether streets of cars other than those of `a` and `b` meet between
    /// the two, whichever way they are driven.
    pub(super) fn others_meet(&self, a: usize, b: usize) -> bool {
        let at = self.net.edge_to(a);
        let mut edges = self.net.out_edges(at).iter().chain(self.net.in_edges(at));
        edges.any(|&e| {
            let e = e as usize;
            let of_path = e / 2 == a / 2 || e / 2 == b / 2;
            !of_path && (self.open_to_cars(e) || self.open_to_cars(e ^ 1))
        })
    }

    /// Degrees from straight on of the turn from `a` onto `b`, -180 to
    /// 180, positive to the right.
    pub(super) fn angle(&self, a: usize, b: usize) -> i32 {
        fold(self.net.in_angle(b) - self.net.out_angle(a))
    }

    /// Degrees that a car turns along edge `e`, from the bearing it enters it
    /// by to the one it leaves it by, positive to the right: what it turns
    /// at each bend of the line, added up. Beyond 180 for a street that goes
    /// round, which its two bearings alone do not tell from a turn to the
    /// other side.
    pub(super) fn bend(&self, e: usize) -> i32 {
        let net = self.net;
        let degrees = |(lat, lon)| (f64::from(lon) / FIXED_FACTOR, f64::from(lat) / FIXED_FACTOR);
        let mut line: Vec<(f64, f64)> = net.pair_points(e / 2).map(degrees).collect();
        line.dedup();
        if e % 2 == 1 {
            line.reverse();
        }
        let pieces = line.windows(2).map(|w| azimuth(w[0], w[1]).to_degrees());
        let pieces = pieces.map(|bearing| bearing.round() as i32);
        let (mut turned, mut from) = (0, net.in_angle(e));
        for to in pieces.chain([net.out_angle(e)]) {
            turned += fold(to - from);
            from = to;
        }
        turned
    }

    pub(super) fn junction(&self, a: usize, b: usize) -> Junction {
        let way = |e: usize| WayOn {
            angle: self.angle(a, e),
            priority: self.priority(e),
            same_street: self.same_street(a, e),
            is_link: self.is_link(e),
        };
        Junction {
            taken: way(b),
            others: self.alternatives(a, b).map(way).collect(),
        }
    }

    /// The edge of the road a car that comes by `a` joins as it takes `b`:
    /// of the other edges into that junction that are no ramps nor slip
    /// lanes, the one that `b` carries on straightest.
    pub(super) fn joined_road(&self, a: usize, b: usize) -> Option<usize> {
        self.net
            .in_edges(self.net.edge_to(a))
            .iter()
            .map(|&e| e as usize)
            .filter(|&e| e != a && e != b ^ 1 && self.open_to_cars(e) && !self.is_link(e))
            .min_by_key(|&e| (self.angle(e, b).abs(), e))
    }
}

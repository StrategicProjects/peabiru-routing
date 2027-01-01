//! What a network built with
//! [`BuildOptions::road_features`](crate::BuildOptions::road_features) knows
//! of each street besides its speed: whether it has a toll, is a ferry or is
//! unpaved (its *marks*), its surface, and whether it is in a large part of
//! the network that is left without some of the marks.

use super::flags::{ALLOWS_CAR, LINK};
use super::StreetNetwork;
use crate::flat::Flat;
use crate::saved::io::{Read, Sink, Source};
use crate::RouteError;

/// The marks, one bit each; a set of them is their sum.
pub(crate) const TOLL: u8 = 1;
pub(crate) const FERRY: u8 = 2;
pub(crate) const UNPAVED: u8 = 4;
/// How many sets of marks there are.
pub(crate) const SETS: usize = 8;

/// The sets of marks given up, one after the other, by a trip that cannot
/// keep off all it was asked to: the fewest first, and of as many, tolls
/// before ferries and ferries before unpaved streets.
const GIVEN_UP: [u8; SETS] = [
    0,
    TOLL,
    FERRY,
    UNPAVED,
    TOLL | FERRY,
    TOLL | UNPAVED,
    FERRY | UNPAVED,
    TOLL | FERRY | UNPAVED,
];

/// Directed edges that make a part of the network a large one.
const LARGE: usize = 1_000;

/// Something of a street that a car trip can be asked to keep off
/// ([`DrivingParams::avoid`](crate::DrivingParams::avoid),
/// [`ItineraryParams::avoid`](crate::ItineraryParams::avoid)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoadFeature {
    /// A street with a toll (`toll=yes` on its way).
    Toll,
    /// A ferry that takes cars (`route=ferry`).
    Ferry,
    /// An unpaved street, by its tags or taken for one
    /// ([`UntaggedStreets`](crate::UntaggedStreets)).
    Unpaved,
}

impl RoadFeature {
    /// Every feature, in this order.
    pub const ALL: &'static [RoadFeature] =
        &[RoadFeature::Toll, RoadFeature::Ferry, RoadFeature::Unpaved];

    /// `"toll"`, `"ferry"` or `"unpaved"`.
    pub fn name(self) -> &'static str {
        match self {
            RoadFeature::Toll => "toll",
            RoadFeature::Ferry => "ferry",
            RoadFeature::Unpaved => "unpaved",
        }
    }

    /// The names of some features in one text, as the tables of the packages
    /// have them: `"toll;ferry"`, and `""` for none.
    pub fn names(features: &[RoadFeature]) -> String {
        let names: Vec<&str> = features.iter().map(|f| f.name()).collect();
        names.join(";")
    }

    pub(crate) fn mark(self) -> u8 {
        match self {
            RoadFeature::Toll => TOLL,
            RoadFeature::Ferry => FERRY,
            RoadFeature::Unpaved => UNPAVED,
        }
    }

    /// Those of a set of marks, in the order of [`RoadFeature::ALL`].
    pub(crate) fn of_marks(marks: u8) -> Vec<RoadFeature> {
        let all = RoadFeature::ALL.iter().copied();
        all.filter(|f| f.mark() & marks != 0).collect()
    }
}

/// The marks a car trip on `net` is to keep off; an error on a network that
/// does not know them.
pub(crate) fn banned(net: &StreetNetwork, avoid: &[RoadFeature]) -> Result<u8, RouteError> {
    if !avoid.is_empty() && net.features.is_none() {
        return Err(RouteError::Invalid(
            "avoid: this network does not know its tolls, ferries and unpaved streets: build it \
             with road_features"
                .into(),
        ));
    }
    Ok(avoid.iter().fold(0, |marks, f| marks | f.mark()))
}

/// What a trip that was asked to keep off `ban` gives up, in the order that
/// it is tried in: nothing first, all of it last.
pub(crate) fn given_up(ban: u8) -> impl Iterator<Item = u8> {
    GIVEN_UP.into_iter().filter(move |up| up & !ban == 0)
}

/// See the module.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RoadFeatures {
    /// Of each edge pair: the marks (bits 0 to 2) and the group of its
    /// surface as it is tagged (bits 3 to 5; see [`surface`](super::surface)).
    pairs: Flat<u8>,
    /// Of each directed edge: bit `b` when it is in a large part of what the
    /// marks `b` leave (see [`StreetNetwork::find_large_parts`]), for `b`
    /// from 1 on. Empty until they are looked for, when all else of the
    /// network is made.
    parts: Flat<u8>,
}

impl RoadFeatures {
    /// Of edge pairs with these marks and surfaces.
    pub(crate) fn of_pairs(pairs: impl Iterator<Item = (u8, u8)>) -> RoadFeatures {
        RoadFeatures {
            pairs: pairs.map(|(marks, group)| marks | group << 3).collect(),
            parts: Flat::default(),
        }
    }

    /// The marks of edge pair `k`.
    #[inline]
    pub(crate) fn marks(&self, k: usize) -> u8 {
        self.pairs[k] & 7
    }

    /// The group of the surface of edge pair `k`, 0 when nothing is said.
    /// Kept with the network for what may come to tell of it; nothing does
    /// yet.
    #[cfg(test)]
    pub(crate) fn surface(&self, k: usize) -> u8 {
        self.pairs[k] >> 3 & 7
    }

    /// Whether directed edge `e` is in a large part of what the marks `ban`
    /// leave.
    #[inline]
    pub(crate) fn in_large_part(&self, e: u32, ban: u8) -> bool {
        self.parts[e as usize] >> ban & 1 != 0
    }

    /// Follow a pair added to the network that is made from no way.
    pub(crate) fn push_unmarked(&mut self) {
        self.pairs.push(0);
        if !self.parts.is_empty() {
            self.parts.extend_from_slice(&[0, 0]);
        }
    }

    /// Give pair `to` what pair `from` has, the other part of a split.
    pub(crate) fn copy(&mut self, from: usize, to: usize) {
        self.pairs[to] = self.pairs[from];
        if !self.parts.is_empty() {
            let both = [self.parts[2 * from], self.parts[2 * from + 1]];
            self.parts[2 * to..2 * to + 2].copy_from_slice(&both);
        }
    }

    /// Those of the pairs that are `kept`, before the large parts are
    /// looked for.
    pub(crate) fn only(&self, kept: impl Fn(usize) -> bool) -> RoadFeatures {
        debug_assert!(self.parts.is_empty());
        let pairs = self.pairs.iter().enumerate();
        RoadFeatures {
            pairs: pairs.filter(|(k, _)| kept(*k)).map(|(_, &x)| x).collect(),
            parts: Flat::default(),
        }
    }

    /// Which of its arrays are used where a saved network is.
    #[cfg(test)]
    pub(crate) fn in_place(&self) -> Vec<(&'static str, bool)> {
        vec![
            ("feature pairs", self.pairs.is_in_place()),
            ("feature parts", self.parts.is_in_place()),
        ]
    }

    /// The section of the road features in a saved network.
    pub(crate) fn save(&self, to: &mut Sink) {
        to.vec(&self.pairs);
        to.vec(&self.parts);
    }

    /// Read the section of a network of `n_pairs` pairs. That the large
    /// parts are those of its streets is for
    /// [`Network::verify`](crate::Network::verify) to see.
    pub(crate) fn load(from: &mut Source, n_pairs: usize) -> Read<RoadFeatures> {
        let what = "road features";
        let features = RoadFeatures {
            pairs: from.flat_of(n_pairs, what)?,
            parts: from.flat_of(2 * n_pairs, what)?,
        };
        from.end()?;
        if from.checks() {
            if features.pairs.iter().any(|&x| x >> 6 != 0) {
                return Err(format!("{what}: a street with marks that there are not"));
            }
            // a street with one of the marks is not in what these leave
            let wrong = |(e, &parts): (usize, &u8)| {
                let marks = features.marks(e / 2);
                parts & 1 != 0
                    || (1..SETS as u8).any(|ban| ban & marks != 0 && parts >> ban & 1 != 0)
            };
            if features.parts.iter().enumerate().any(wrong) {
                return Err(format!("{what}: a street in a part that it is not in"));
            }
        }
        Ok(features)
    }
}

impl StreetNetwork {
    /// The marks of directed edge `e`, none on a network without them.
    #[inline]
    pub(crate) fn marks(&self, e: usize) -> u8 {
        self.features.as_ref().map_or(0, |f| f.marks(e / 2))
    }

    /// Whether directed edge `e` is known to be a ferry, which no point is
    /// ever linked to.
    #[inline]
    pub(crate) fn is_ferry(&self, e: usize) -> bool {
        self.marks(e) & FERRY != 0
    }

    /// Look for the large parts of what is left of the network for a car
    /// that keeps off each set of marks; nothing to do without marks.
    ///
    /// A part is a set of junctions from each of which a car gets to every
    /// other along the streets that have none of the marks (turn
    /// restrictions aside), as large as there are; its edges are those
    /// between two of its junctions. It is a large one when it has
    /// [`LARGE`] directed edges or more. A network of which the marks leave
    /// no such part, as that of a village, has the largest there is instead,
    /// or those as large as it.
    ///
    /// Done when the network is built and saved with it: it takes a look at
    /// all of it, and a trip should not.
    pub(crate) fn find_large_parts(&mut self) {
        self.find_parts_of(LARGE);
    }

    /// [`StreetNetwork::find_large_parts`] with another number of edges.
    pub(crate) fn find_parts_of(&mut self, large: usize) {
        let Some(features) = &self.features else {
            return;
        };
        let n = self.n_edges();
        let open = |e: usize| self.edge_flags[e] & (ALLOWS_CAR | LINK) == ALLOWS_CAR;
        let there = (0..n).filter(|&e| open(e));
        let there = there.fold(0, |all, e| all | features.marks(e / 2));
        // (without a ferry, say, what is left without ferries is the same)
        let some: Vec<u8> = (0..SETS as u8).filter(|ban| ban & !there == 0).collect();
        let mut parts = vec![0u8; n];
        // One at a time: each takes some tens of bytes per vertex while it is
        // looked for, and all of them together a few seconds in Brazil.
        for ban in some {
            // the sets that leave the same as this one
            let bits = (1..SETS as u8).filter(|set| set & there == ban);
            let bits = bits.fold(0u8, |bits, set| bits | 1 << set);
            if bits == 0 {
                continue;
            }
            let left = |e: usize| open(e) && features.marks(e / 2) & ban == 0;
            for e in large_parts(self, &left, large) {
                parts[e as usize] |= bits;
            }
        }
        self.features.as_mut().expect("there").parts = parts.into();
    }

    /// Whether the large parts are those of the streets.
    pub(crate) fn check_large_parts(&self) -> Read<()> {
        let Some(features) = &self.features else {
            return Ok(());
        };
        let mut again = self.clone();
        again.find_large_parts();
        match again.features.as_ref() == Some(features) {
            true => Ok(()),
            false => Err("road features: a street in a part that it is not in".to_string()),
        }
    }
}

/// The edges of the large parts of the network of the edges `left`.
fn large_parts(net: &StreetNetwork, left: &dyn Fn(usize) -> bool, large: usize) -> Vec<u32> {
    let part_of = super::build::strongly_connected_components(net, left);
    let n = part_of.iter().max().map_or(0, |&most| most as usize + 1);
    let within = |e: usize| {
        let part = part_of[net.edge_from(e)];
        (left(e) && part == part_of[net.edge_to(e)]).then_some(part as usize)
    };
    let mut size = vec![0usize; n];
    for part in (0..net.n_edges()).filter_map(within) {
        size[part] += 1;
    }
    let most = size.iter().max().copied().unwrap_or(0);
    let least = large.min(most);
    let large = |e: &usize| within(*e).is_some_and(|part| size[part] >= least);
    (0..net.n_edges()).filter(large).map(|e| e as u32).collect()
}

#[cfg(test)]
mod tests;

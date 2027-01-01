//! What the tags of a way say of its surface, its toll and its ferry, and
//! what is taken of the streets that say nothing
//! ([`BuildOptions::road_features`](crate::BuildOptions::road_features),
//! [`BuildOptions::surface_speeds`](crate::BuildOptions::surface_speeds)).
//!
//! The factors of [`SurfaceSpeeds`] and the classes of [`UntaggedStreets`]
//! are choices of this project. The order of the surfaces and the words that
//! go with each follow what routing profiles for cars have in common (those
//! of OSRM, Valhalla and GraphHopper were read), none of which multiplies
//! the speed by these numbers.

use super::features::{RoadFeatures, FERRY, TOLL, UNPAVED};
use super::flags::{ALLOWS_CAR, LINK};
use super::labels::{car_directions, is_not_there, is_refusal, speed_to_cms, tag};
use super::StreetNetwork;
use std::collections::HashMap;

/// The groups of surfaces, from the best to the worst; 0 is for a street of
/// which nothing is said.
pub(crate) const PAVED: u8 = 1;
pub(crate) const ROUGH: u8 = 2;
pub(crate) const COBBLE: u8 = 3;
/// From this one on, a street is unpaved.
pub(crate) const COMPACTED: u8 = 4;
pub(crate) const GRAVEL: u8 = 5;
pub(crate) const EARTH: u8 = 6;
pub(crate) const SOFT: u8 = 7;

/// The names of the groups, from [`PAVED`] on: those of the first fields of
/// [`SurfaceSpeeds`].
const GROUPS: [&str; 7] = [
    "paved",
    "rough_paved",
    "cobble",
    "compacted",
    "gravel",
    "earth",
    "soft",
];

/// The name of a group, `None` for 0.
pub(crate) fn group_name(group: u8) -> Option<&'static str> {
    GROUPS.get(usize::from(group).checked_sub(1)?).copied()
}

/// How much slower a car goes on each kind of surface, for
/// [`BuildOptions::surface_speeds`](crate::BuildOptions::surface_speeds).
/// Fill it in by changing the fields of [`SurfaceSpeeds::default()`].
///
/// The first seven are what the speed of a street is multiplied by, above 0
/// and up to 1, by the group its `surface` tag is in (the one with the lowest
/// factor here, when the tag has several values) or, without one, its
/// `tracktype`. The others are the highest speeds, in km/h, on a street with
/// such a `smoothness`, whatever its surface. No speed is ever raised.
///
/// The default values are a choice of this project, not measured nor taken
/// from a published source: give your own where you have better ones.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct SurfaceSpeeds {
    /// `asphalt`, `concrete`, `paved` and the like (1, the speed as it is).
    pub paved: f64,
    /// `paving_stones`, `sett`, `bricks` and the like, and `tracktype`
    /// `grade1` (0.9).
    pub rough_paved: f64,
    /// `cobblestone`, `unhewn_cobblestone` and the like (0.7).
    pub cobble: f64,
    /// `compacted`, `fine_gravel` (0.8).
    pub compacted: f64,
    /// `gravel`, `pebblestone`, `unpaved` and the like, `tracktype`
    /// `grade2`, and the streets taken for unpaved that say nothing
    /// ([`UntaggedStreets`]) (0.65).
    pub gravel: f64,
    /// `dirt`, `earth`, `ground`, `clay` and the like, and `tracktype`
    /// `grade3` and `grade4` (0.55).
    pub earth: f64,
    /// `sand`, `mud`, `grass` and the like, and `tracktype` `grade5` (0.35).
    pub soft: f64,
    /// `smoothness=intermediate` (80 km/h).
    pub intermediate: f64,
    /// `smoothness=bad` (40 km/h).
    pub bad: f64,
    /// `smoothness=very_bad` (20 km/h).
    pub very_bad: f64,
    /// `smoothness=horrible` (10 km/h).
    pub horrible: f64,
    /// `smoothness=very_horrible` (5 km/h).
    pub very_horrible: f64,
    /// `smoothness=impassable` (5 km/h): the street stays open.
    pub impassable: f64,
}

impl Default for SurfaceSpeeds {
    fn default() -> Self {
        SurfaceSpeeds {
            paved: 1.0,
            rough_paved: 0.9,
            cobble: 0.7,
            compacted: 0.8,
            gravel: 0.65,
            earth: 0.55,
            soft: 0.35,
            intermediate: 80.0,
            bad: 40.0,
            very_bad: 20.0,
            horrible: 10.0,
            very_horrible: 5.0,
            impassable: 5.0,
        }
    }
}

impl SurfaceSpeeds {
    /// The factors by group, and the highest speeds by [`smoothness_of`].
    fn tables(&self) -> ([f64; 8], [f64; 7]) {
        let factors = [
            1.0,
            self.paved,
            self.rough_paved,
            self.cobble,
            self.compacted,
            self.gravel,
            self.earth,
            self.soft,
        ];
        let most = [
            f64::INFINITY,
            self.intermediate,
            self.bad,
            self.very_bad,
            self.horrible,
            self.very_horrible,
            self.impassable,
        ];
        (factors, most)
    }

    /// Every value with the name of its field, in their order.
    pub fn values(&self) -> Vec<(&'static str, f64)> {
        let (f, k) = self.tables();
        let mut values: Vec<_> = GROUPS.into_iter().zip(f.into_iter().skip(1)).collect();
        values.extend([
            ("intermediate", k[1]),
            ("bad", k[2]),
            ("very_bad", k[3]),
            ("horrible", k[4]),
            ("very_horrible", k[5]),
            ("impassable", k[6]),
        ]);
        values
    }

    /// Change the value of the field `name`; `false` when there is none of
    /// that name.
    pub fn set(&mut self, name: &str, value: f64) -> bool {
        let field = match name {
            "paved" => &mut self.paved,
            "rough_paved" => &mut self.rough_paved,
            "cobble" => &mut self.cobble,
            "compacted" => &mut self.compacted,
            "gravel" => &mut self.gravel,
            "earth" => &mut self.earth,
            "soft" => &mut self.soft,
            "intermediate" => &mut self.intermediate,
            "bad" => &mut self.bad,
            "very_bad" => &mut self.very_bad,
            "horrible" => &mut self.horrible,
            "very_horrible" => &mut self.very_horrible,
            "impassable" => &mut self.impassable,
            _ => return false,
        };
        *field = value;
        true
    }

    /// An error that says which value makes no sense, when one does: a
    /// factor must be above 0 and up to 1, and a speed above 0.
    pub fn check(&self) -> Result<(), String> {
        for (i, (name, value)) in self.values().into_iter().enumerate() {
            let most = if i < 7 { 1.0 } else { f64::INFINITY };
            if !(value > 0.0 && value <= most) {
                let wanted = match i < 7 {
                    true => "a factor above 0 and up to 1",
                    false => "a speed above 0 km/h",
                };
                return Err(format!(
                    "surface_speeds: {name} must be {wanted}, got {value}"
                ));
            }
        }
        Ok(())
    }
}

/// Which streets with neither `surface` nor `tracktype` are taken for
/// unpaved, for
/// [`BuildOptions::untagged_streets`](crate::BuildOptions::untagged_streets):
/// by their class and by how many streets there are around them. Streets of
/// no class of the list are taken for paved.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct UntaggedStreets {
    /// A value of the `highway` tag, and below how many car street segments
    /// that start in the same cell of 0.01 by 0.01 degrees (some 1.1 km a
    /// side) an untagged street of it is unpaved; `u32::MAX` for always. The
    /// cell of a segment is that of its first point. The first row of a
    /// class counts; at most 255 rows.
    ///
    /// By default `track` and `unclassified` always, `service` below 80, and
    /// `residential`, `living_street` and `tertiary` below 20.
    pub unpaved_below: Vec<(String, u32)>,
}

impl Default for UntaggedStreets {
    fn default() -> Self {
        let rows = [
            ("track", u32::MAX),
            ("unclassified", u32::MAX),
            ("service", 80),
            ("residential", 20),
            ("living_street", 20),
            ("tertiary", 20),
        ];
        UntaggedStreets {
            unpaved_below: rows.map(|(class, n)| (class.to_string(), n)).to_vec(),
        }
    }
}

impl UntaggedStreets {
    pub(crate) fn check(&self) -> Result<(), String> {
        match self.unpaved_below.len() {
            0..=255 => Ok(()),
            n => Err(format!(
                "untagged_streets: {n} classes, and 255 is the most there can be"
            )),
        }
    }

    /// The row of a `highway` value, from 1; 0 when it has none.
    fn row(&self, highway: &str) -> u8 {
        let same = |row: &(String, u32)| row.0.eq_ignore_ascii_case(highway.trim());
        let row = self.unpaved_below.iter().position(same);
        row.map_or(0, |i| i as u8 + 1)
    }
}

/// The group of one word of a `surface` tag, 0 when it is not known. The
/// words in Portuguese and Spanish are those mappers write in the extracts
/// of Brazil, Argentina and Chile.
fn group_of_word(word: &str) -> u8 {
    match word {
        "asphalt" | "paved" | "concrete" | "concrete:plates" | "concrete:lanes" | "chipseal"
        | "cement" | "bitumen" | "metal" | "metal_grid" | "wood" | "tar" | "pavement"
        | "asfalto" | "pavimentada" | "pavimentado" => PAVED,
        "paving_stones" | "paving_stones:30" | "sett" | "bricks" | "brick" | "interlock"
        | "grass_paver" | "stone_blocks" | "bloquete" => ROUGH,
        "cobblestone"
        | "unhewn_cobblestone"
        | "cobblestone:flattened"
        | "paralelepipedo"
        | "paralelep\u{ed}pedo"
        | "pedra" => COBBLE,
        "compacted" | "fine_gravel" => COMPACTED,
        "gravel" | "unpaved" | "pebblestone" | "cascalho" | "ripio" | "rock" | "rocks"
        | "stone" | "laterite" => GRAVEL,
        "ground" | "dirt" | "earth" | "clay" | "soil" | "terra" | "tierra" | "red_earth"
        | "natural" => EARTH,
        "sand" | "mud" | "grass" | "snow" | "ice" | "salt" | "woodchips" | "areia" => SOFT,
        _ => 0,
    }
}

/// The groups of the values of a `surface` tag that are known, as a set: the
/// bit of [`PAVED`] is 1, and that of each after it twice the one before.
fn surface_groups(value: &str) -> u8 {
    let value = value.to_lowercase();
    let words = value.split([';', ',', '/']);
    let groups = words.map(|w| group_of_word(w.trim()));
    groups.fold(0, |set, group| set | bit_of(group))
}

/// The set of a group alone, empty for 0.
fn bit_of(group: u8) -> u8 {
    (1u16 << group >> 1) as u8
}

/// The group of a `tracktype` value.
fn track_group(value: &str) -> u8 {
    match value.trim() {
        "grade1" => ROUGH,
        "grade2" => GRAVEL,
        "grade3" | "grade4" => EARTH,
        "grade5" => SOFT,
        _ => 0,
    }
}

/// The place of a `smoothness` value among the highest speeds of
/// [`SurfaceSpeeds::tables`], 0 when it has none.
fn smoothness_of(value: &str) -> u8 {
    match value.trim() {
        "intermediate" => 1,
        "bad" => 2,
        "very_bad" => 3,
        "horrible" => 4,
        "very_horrible" => 5,
        "impassable" => 6,
        _ => 0,
    }
}

/// What the tags of a way say, in few bits, for it is kept of every edge
/// pair until the ways around it are known: the toll (1 bit) and the ferry
/// (1), the worst group of the surface (3), the smoothness (3) and, in the
/// last 8, the set of all the groups of the surface or, when there is none,
/// the row of its class in [`UntaggedStreets`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WayNote(u16);

impl WayNote {
    pub(crate) fn of(tags: &[(&str, &str)], untagged: &UntaggedStreets, ferry: bool) -> WayNote {
        let toll = tag(tags, "toll") == Some("yes");
        let marks = (u16::from(toll) * u16::from(TOLL)) | (u16::from(ferry) * u16::from(FERRY));
        if ferry {
            return WayNote(marks);
        }
        let groups = match tag(tags, "surface").map_or(0, surface_groups) {
            0 => tag(tags, "tracktype").map_or(0, |v| bit_of(track_group(v))),
            groups => groups,
        };
        let group = (u8::BITS - groups.leading_zeros()) as u16;
        let smoothness = tag(tags, "smoothness").map_or(0, smoothness_of);
        let last = match groups {
            0 => tag(tags, "highway").map_or(0, |h| untagged.row(h)),
            groups => groups,
        };
        WayNote(marks | group << 2 | u16::from(smoothness) << 5 | u16::from(last) << 8)
    }

    fn marks(self) -> u8 {
        self.0 as u8 & (TOLL | FERRY)
    }
    pub(crate) fn is_ferry(self) -> bool {
        self.marks() & FERRY != 0
    }
    /// The worst group of the surface, 0 when the tags say none.
    fn group(self) -> u8 {
        (self.0 >> 2) as u8 & 7
    }
    /// The groups of the surface: one or more, or none.
    fn groups(self) -> impl Iterator<Item = u8> {
        let set = match self.group() {
            0 => 0,
            _ => (self.0 >> 8) as u8,
        };
        (PAVED..=SOFT).filter(move |&group| set & bit_of(group) != 0)
    }
    fn smoothness(self) -> u8 {
        (self.0 >> 5) as u8 & 7
    }
    /// The row of the class, of a street whose tags say nothing.
    fn row(self) -> u8 {
        match self.group() {
            0 => (self.0 >> 8) as u8,
            _ => 0,
        }
    }
}

/// Slow the streets of `net` by their surfaces, when there are `speeds`, and
/// give what is to be kept of them. `notes` is of every edge pair.
///
/// Called when the streets that cars may not use are known, and before
/// anything but the ways cuts them: where the untagged ones are taken for
/// unpaved then depends on the ways alone.
pub(crate) fn apply(
    net: &mut StreetNetwork,
    notes: &[WayNote],
    speeds: Option<&SurfaceSpeeds>,
    untagged: &UntaggedStreets,
) -> RoadFeatures {
    let by_car = |k: usize| {
        let flags = net.edge_flags[2 * k] | net.edge_flags[2 * k + 1];
        flags & ALLOWS_CAR != 0 && flags & LINK == 0 && !notes[k].is_ferry()
    };
    let cell = |k: usize| {
        let v = net.pair_from[k] as usize;
        let of = |x: i32| x.div_euclid(100_000);
        (of(net.v_lat[v]), of(net.v_lon[v]))
    };
    let mut streets: HashMap<(i32, i32), u32> = HashMap::new();
    for k in (0..notes.len()).filter(|&k| by_car(k)) {
        *streets.entry(cell(k)).or_default() += 1;
    }
    let taken_for_unpaved = |k: usize| {
        let Some(row) = usize::from(notes[k].row()).checked_sub(1) else {
            return false;
        };
        let below = untagged.unpaved_below[row].1;
        by_car(k) && (below == u32::MAX || streets[&cell(k)] < below)
    };
    // the group that it goes by, and whether it was tagged
    let groups = (0..notes.len()).map(|k| match notes[k].group() {
        0 if taken_for_unpaved(k) => (GRAVEL, false),
        group => (group, true),
    });
    let groups: Vec<(u8, bool)> = groups.collect();
    if let Some((factors, most)) = speeds.map(SurfaceSpeeds::tables) {
        for (e, speed) in net.edge_speed_cms.iter_mut().enumerate() {
            let (note, (group, _)) = (notes[e / 2], groups[e / 2]);
            if note.is_ferry() {
                continue;
            }
            // (of several surfaces the one that slows the most by this table,
            // which need not be the worst: cobblestones are paved)
            let factor = note.groups().map(|group| factors[usize::from(group)]);
            let slower = f64::from(*speed) * factor.fold(factors[usize::from(group)], f64::min);
            let most = most[usize::from(note.smoothness()).min(6)] / 3.6 * 100.0;
            // (factors are up to 1: this is never more than it was)
            *speed = slower.min(most).round().max(1.0) as i16;
        }
    }
    let pairs = notes.iter().zip(groups).map(|(note, (group, tagged))| {
        let unpaved = if group >= COMPACTED { UNPAVED } else { 0 };
        (note.marks() | unpaved, if tagged { group } else { 0 })
    });
    RoadFeatures::of_pairs(pairs)
}

/// Whether a way is the line of a ferry that there is, by the tags that say
/// so of a street.
pub(crate) fn is_ferry(tags: &[(&str, &str)]) -> bool {
    tag(tags, "route") == Some("ferry") && !is_not_there(tags)
}

/// Whether a ferry takes cars: what its most precise tag about them says;
/// without one, yes, unless only people on foot or by bicycle are mentioned.
fn takes_cars(tags: &[(&str, &str)]) -> bool {
    let about_cars = ["motorcar", "motor_vehicle", "vehicle", "access"];
    if let Some(v) = about_cars.iter().find_map(|k| tag(tags, k)) {
        return !is_refusal(v);
    }
    let takes = |k: &str| tag(tags, k).is_some_and(|v| !is_refusal(v));
    takes("hgv") || !(takes("foot") || takes("bicycle"))
}

/// Seconds of a `duration` tag: `hh:mm`, `hh:mm:ss`, minutes alone, or an
/// ISO 8601 duration of hours, minutes and seconds (`PT1H30M`).
fn duration_s(value: &str) -> Option<f64> {
    let value = value.trim();
    let seconds = if let Some(iso) = value.strip_prefix("PT") {
        let (mut all, mut rest) = (0.0, iso);
        while let Some(end) = rest.find(|c: char| !c.is_ascii_digit() && c != '.') {
            let number: f64 = rest[..end].parse().ok()?;
            all += number
                * match rest.as_bytes()[end] {
                    b'H' => 3600.0,
                    b'M' => 60.0,
                    b'S' => 1.0,
                    _ => return None,
                };
            rest = &rest[end + 1..];
        }
        if !rest.is_empty() {
            return None;
        }
        all
    } else {
        let digits = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        let parts: Vec<&str> = value.split(':').map(str::trim).collect();
        if !parts.iter().all(digits) {
            return None;
        }
        let parts: Option<Vec<f64>> = parts.iter().map(|p| p.parse().ok()).collect();
        match parts?[..] {
            [m] => 60.0 * m,
            [h, m] => 3600.0 * h + 60.0 * m,
            [h, m, s] => 3600.0 * h + 60.0 * m + s,
            _ => return None,
        }
    };
    (seconds > 0.0 && seconds.is_finite()).then_some(seconds)
}

/// The fastest a ferry may be by its `duration` tag, km/h: one that says
/// more has an error in it, and is given a speed by its length.
const FASTEST_FERRY: f64 = 100.0;

/// The slowest, km/h, likewise: `10:00` is ten hours, and is written for ten
/// minutes on crossings of some hundred metres. A choice of this project: of
/// the 71 ferries for cars with a `duration` in Brazil, 11 are slower, up to
/// 0.30 km/h, and none of the 51 in Argentina and Chile. The next three, from
/// 0.46 to 0.49 km/h, are short crossings with a long wait.
const SLOWEST_FERRY: f64 = 0.4;

/// How a car goes along a ferry: whether it may, forward and backward, and
/// the speed, cm/s, which is that of the crossing by its `duration`: to the
/// whole cm/s, so that the slowest crossing may be off its `duration` by 5 in
/// a hundred (3 is the most in the three countries above). Without one, or
/// with one that no ferry takes, it is 10 km/h for a ferry of less than 2 km,
/// 20 below 8 km and 30 from there on, all with the waits in them that short
/// crossings are mostly of. Of a way that is not `whole`, with a node that
/// the file does not have, `metres` is a part that says nothing of the speed
/// with a `duration`, which is that of all of it.
pub(crate) fn ferry_of(tags: &[(&str, &str)], metres: f64, whole: bool) -> ([bool; 2], i16) {
    let by_length = match metres {
        m if m < 2_000.0 => 10.0,
        m if m < 8_000.0 => 20.0,
        _ => 30.0,
    };
    let by_duration = tag(tags, "duration")
        .and_then(duration_s)
        .map(|s| metres / s * 3.6)
        .filter(|kmh| whole && (SLOWEST_FERRY..=FASTEST_FERRY).contains(kmh));
    let speed = speed_to_cms((by_duration.unwrap_or(by_length) / 3.6) as f32);
    let directions = match takes_cars(tags) {
        true => car_directions(tags),
        false => [false; 2],
    };
    (directions, speed)
}

#[cfg(test)]
mod tests;

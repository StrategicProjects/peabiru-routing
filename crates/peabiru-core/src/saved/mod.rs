//! Saving a built network and reading it back ([`Network::save`],
//! [`Network::load`], [`Network::to_bytes`], [`Network::from_bytes`]), or
//! using it where it is ([`Network::save_mappable`], [`Network::open`],
//! [`Network::to_mappable_bytes`], [`Network::open_bytes`],
//! [`Network::verify`]).
//!
//! # The format (versions 1 to 4)
//!
//! Little-endian throughout. A header of 64 bytes:
//!
//! | bytes | |
//! |---|---|
//! | 0..8 | the signature `\x89PEABIRU` |
//! | 8..12 | the format version, `u32` |
//! | 12..16 | flags, `u32`: zero in versions 1 and 2; from 3 on, bit 0 is a network for cars alone, and bit 1 one with road features |
//! | 16..48 | the version of peabiru-core that wrote the file, UTF-8, padded with zeros |
//! | 48..56 | the length of everything after the header, `u64` |
//! | 56..64 | the checksum, `u64` |
//!
//! then the sections, each a header of 16 bytes (a tag of four ASCII
//! letters, four zero bytes, the length of its body as `u64`) and its
//! body, a whole number of 8-byte words. The checksum is that of everything
//! after the header followed by the header's first 56 bytes, so it covers
//! every byte of the file but itself. It goes over the 8-byte words by 64-bit
//! FNV-1a in version 1 and by the round of XXH64 from 2 on, which sees
//! changes that the other does not ([`Checksum`]). The sections, in this
//! order:
//!
//! | versions 1 to 3 | version 4 | |
//! |---|---|---|
//! | `STRT` | `VERT` | street vertices, and in `STRT` the edges and their lines |
//! | | `EDGE` | street edges |
//! | | `GEOM` | their lines |
//! | | `ADJC` | the edges that leave and enter each vertex |
//! | `SIDX` | `SIDX` | the spatial index of the street edges |
//! | `RULE` | `TURN` | turn restrictions, and in `TURN` the edges they start on |
//! | | `SLOP` | the elevation model and slope factors (in `RULE` before) |
//! | `FEED` | `FEED` | the GTFS feeds and what loading them found |
//! | `STOP` | `STOP` | transit stops |
//! | `SERV` | `SERV` | services (calendars) |
//! | `PATT` | `PATT` | routes, trip patterns, trips and their times |
//! | `SHAP` | `SHAP` | shapes and the stops' places along them |
//! | `XFER` | `XFER` | transfers between stops |
//! | `TREE` | `TREE` | the streets reached on foot from each stop |
//! | `NOTE` | `NOTE` | the caller's notes ([`Network::set_note`]) |
//! | `SCEN` | `SCEN` | the summary of the scenarios the network was derived with |
//! | `NAME` | `NAME` | the names of the streets, in a network that has them |
//! | `ROAD` | `ROAD` | tolls, ferries, unpaved streets and surfaces, in a network that has them |
//! | `CARH`, `CARU`, `CARD` | the same | the hierarchy of the car trips, in a network that has it: its nodes, and the arcs up and down |
//!
//! A network built with neither street names
//! ([`BuildOptions::street_names`](crate::BuildOptions::street_names)) nor
//! a car hierarchy
//! ([`BuildOptions::car_hierarchy`](crate::BuildOptions::car_hierarchy)) is
//! written in version 1, the first twelve sections; one with names alone in
//! version 2, the same twelve and `NAME`; and one with a car hierarchy, or
//! for cars alone
//! ([`BuildOptions::car_only`](crate::BuildOptions::car_only)), or with road
//! features
//! ([`BuildOptions::road_features`](crate::BuildOptions::road_features)), in
//! version 3, the twelve and those of the others that it has (without a
//! hierarchy only when it is one of the last two). Any network is written in
//! version 4 when it is to be used where it is. All are read; a file with
//! other sections than those of its version is refused, and so is one with
//! a flag that is not known.
//!
//! With bit 1 of the flags there is a section `ROAD`, and the seconds of the
//! arcs in `CARU` and `CARD` have the marks of what they go along in their
//! three highest bits; without it there is neither. The arcs of a node are
//! then in the order of the nodes they go to and of their weights, and of two
//! to the same node none is as fast as the other with no more marks, which is
//! checked: so they are eight at most.
//!
//! A table of numbers is its length (`u64`) and its values in bulk,
//! padded with zeros to a multiple of 8 bytes; lists of lists are a table
//! of offsets and the items end to end; texts are a table of offsets and
//! their UTF-8 bytes (see [`io`]). What each section holds is in
//! `street/saved.rs`, `street/names.rs`, `street/car_hierarchy/saved.rs`
//! and `transit/saved.rs`.
//!
//! So every table starts at a multiple of 8 bytes, in every version. What
//! version 4 adds is that the tables of the streets, of their names and of
//! the car hierarchy are the arrays the network has in memory, all of them
//! (the lists by vertex and by edge that versions 1 to 3 leave to be made
//! again) and each value whole (the two coordinates of a point together).
//!
//! # Reading
//!
//! Reading trusts nothing: the signature, the version, the lengths and
//! the checksum are checked, every length against the bytes that are
//! there before anything is allocated from it, and every index against
//! the table it points into, so that a file that is cut short, damaged or
//! made up gives an error and never a network that fails later. What is there
//! twice has to agree: for one, each turn restriction with the mark of the edge
//! it starts on and with those of the searches that go backwards
//! (`check_turns` in `street/saved.rs`, which says what of them is not
//! checked).
//!
//! # Using a file where it is
//!
//! [`Network::open`] and [`Network::open_bytes`] make the arrays of the
//! streets, the names and the hierarchy slices of the bytes
//! (`crate::flat`), and check of them what takes no time by their size: the
//! header, the kinds and lengths of the sections, that the tables fill
//! them, and that those that go together are of the same length. The split
//! pairs of `SIDX` (the streets that stops and park-and-rides cut), which
//! are few, and all of public transport are read into memory and checked as
//! above. So an index out of range in a street array is found when it is
//! used, by the checks of every slice of Rust: the call panics. No query
//! counts on a file being right for more than that: loops end whatever the
//! numbers are, and no unchecked access is made. [`Network::verify`] makes
//! the checks that were left out.
//!
//! # What the checks are for
//!
//! They find damage, and keep a program from failing on whatever file it is
//! given. That a network is the one that a build gave is not something a file
//! can show: one made up on purpose has the right checksum too, and streets,
//! timetables or arcs of the hierarchy that are not there are not missed.
//! (That every step of the streets has an arc as good could be looked for, but
//! takes half as long again as the whole of `verify`, and a hierarchy without
//! some of its shortcuts would still pass.) For that, files are signed, or
//! published with a cryptographic hash.

pub(crate) mod cache;
pub(crate) mod io;
mod map;

use crate::flat::{Held, Owner};
use crate::street::car_hierarchy::CarHierarchy;
use crate::street::features::RoadFeatures;
use crate::street::names::StreetNames;
use crate::street::saved as street;
use crate::transit::saved as transit;
use crate::{Network, NetworkError};
use io::{Bad, Checksum, Sink, Source};
use std::io::{Read as _, Seek as _, Write as _};
use std::path::Path;
use std::sync::Arc;

const MAGIC: [u8; 8] = *b"\x89PEABIRU";
/// The versions of the format this crate writes and reads: of a network
/// without street names, of one with them, of one with a car hierarchy or
/// for cars alone, with names or without, and of any network saved to be
/// used in place.
const FORMAT: u32 = 1;
const FORMAT_NAMES: u32 = 2;
const FORMAT_CAR: u32 = 3;
const FORMAT_IN_PLACE: u32 = 4;
const IN_PLACE_BYTES: [u8; 4] = FORMAT_IN_PLACE.to_le_bytes();
/// The flag of the header, from version [`FORMAT_CAR`] on, of a network
/// built with [`BuildOptions::car_only`](crate::BuildOptions::car_only).
const CAR_ONLY: u32 = 1;
/// That of one built with
/// [`BuildOptions::road_features`](crate::BuildOptions::road_features).
const ROAD_FEATURES: u32 = 2;
const HEADER: usize = 64;
const SECTION_HEADER: usize = 16;
/// Bytes of the header kept for the version of the crate.
const VERSION_BYTES: usize = 32;

/// The sections of versions 1 to 3, in the order of the file.
const TAGS: [[u8; 4]; 17] = [
    *b"STRT", *b"SIDX", *b"RULE", *b"FEED", *b"STOP", *b"SERV", *b"PATT", *b"SHAP", *b"XFER",
    *b"TREE", *b"NOTE", *b"SCEN", *b"NAME", *b"ROAD", *b"CARH", *b"CARU", *b"CARD",
];
/// The place of `NAME` in [`TAGS`].
const NAMES: usize = 12;
/// The sections of version [`FORMAT_IN_PLACE`].
const TAGS_IN_PLACE: [[u8; 4]; 21] = [
    *b"VERT", *b"EDGE", *b"GEOM", *b"ADJC", *b"SIDX", *b"TURN", *b"SLOP", *b"FEED", *b"STOP",
    *b"SERV", *b"PATT", *b"SHAP", *b"XFER", *b"TREE", *b"NOTE", *b"SCEN", *b"NAME", *b"ROAD",
    *b"CARH", *b"CARU", *b"CARD",
];

/// The sections of a file of version `format`, `None` for a version this
/// crate does not read.
fn sections_of(format: u32) -> Option<&'static [[u8; 4]]> {
    match format {
        FORMAT => Some(&TAGS[..NAMES]),
        FORMAT_NAMES => Some(&TAGS[..=NAMES]),
        FORMAT_CAR => Some(&TAGS),
        FORMAT_IN_PLACE => Some(&TAGS_IN_PLACE),
        _ => None,
    }
}

/// The checksum that a file of version `format` has, of nothing yet.
fn checksum_of(format: u32) -> Checksum {
    match format {
        FORMAT => Checksum::plain(),
        _ => Checksum::mixed(),
    }
}

/// How many sections, from `tag` on, a file of version `format` with these
/// flags may be without, all of them or none: the names in versions 3 and 4,
/// the road features where no flag says that they are there, and the three
/// of the car hierarchy in version 4 and, for cars alone or with road
/// features, in version 3.
fn may_lack(format: u32, flags: u32, tag: &[u8; 4]) -> usize {
    match tag {
        b"NAME" if format >= FORMAT_CAR => 1,
        b"ROAD" if flags & ROAD_FEATURES == 0 => 1,
        b"CARH" if format == FORMAT_IN_PLACE || (format == FORMAT_CAR && flags != 0) => 3,
        _ => 0,
    }
}

/// What section `tag` holds, for people.
fn what_is(tag: &[u8; 4]) -> &'static str {
    match tag {
        b"STRT" => "street vertices and edges",
        b"VERT" => "street vertices",
        b"EDGE" => "street edges",
        b"GEOM" => "lines of the streets",
        b"ADJC" => "edges by vertex",
        b"SIDX" => "spatial index of the streets",
        b"RULE" => "turn restrictions, slopes",
        b"TURN" => "turn restrictions",
        b"SLOP" => "slopes",
        b"FEED" => "GTFS feeds",
        b"STOP" => "stops",
        b"SERV" => "services",
        b"PATT" => "routes, patterns and trips",
        b"SHAP" => "shapes",
        b"XFER" => "transfers",
        b"TREE" => "walks from the stops",
        b"NOTE" => "notes",
        b"SCEN" => "scenarios",
        b"NAME" => "street names",
        b"ROAD" => "tolls, ferries and surfaces",
        b"CARH" => "car hierarchy: nodes",
        b"CARU" => "car hierarchy: arcs up",
        b"CARD" => "car hierarchy: arcs down",
        _ => "",
    }
}

/// The header of a file of version `format`, with `flags`, whose sections
/// take `payload` bytes, without its checksum (the last 8 bytes, zero here).
fn header(format: u32, flags: u32, payload: u64) -> [u8; HEADER] {
    let mut h = [0u8; HEADER];
    h[..8].copy_from_slice(&MAGIC);
    h[8..12].copy_from_slice(&format.to_le_bytes());
    h[12..16].copy_from_slice(&flags.to_le_bytes());
    // a version too long for its place (none so far) is cut at a
    // character boundary
    let mut v = crate::VERSION;
    while v.len() > VERSION_BYTES {
        let mut end = v.len() - 1;
        while !v.is_char_boundary(end) {
            end -= 1;
        }
        v = &v[..end];
    }
    h[16..16 + v.len()].copy_from_slice(v.as_bytes());
    h[48..56].copy_from_slice(&payload.to_le_bytes());
    h
}

fn section_header(tag: [u8; 4], len: u64) -> [u8; SECTION_HEADER] {
    let mut h = [0u8; SECTION_HEADER];
    h[..4].copy_from_slice(&tag);
    h[8..].copy_from_slice(&len.to_le_bytes());
    h
}

/// Write the body of section `tag` of `net` to `to`.
fn section(net: &Network, tag: &[u8; 4], to: &mut Sink) {
    let (streets, layer, data) = (net.street(), net.layer(), net.transit_pair().map(|p| p.1));
    let car = || {
        let h = streets.car_hierarchy.as_ref();
        h.expect("a file with a car hierarchy")
    };
    match tag {
        b"STRT" => street::save_arrays(streets, to),
        b"SIDX" => street::save_index(streets, to),
        b"RULE" => street::save_rules(streets, to),
        b"VERT" => street::save_vertices(streets, to),
        b"EDGE" => street::save_edges(streets, to),
        b"GEOM" => street::save_geometry(streets, to),
        b"ADJC" => street::save_adjacency(streets, to),
        b"TURN" => street::save_turns(streets, to),
        b"SLOP" => street::save_slopes(streets, to),
        b"FEED" => transit::save_feeds(layer, to),
        b"STOP" => transit::save_stops(layer, to),
        b"SERV" => transit::save_services(layer, to),
        b"PATT" => transit::save_patterns(layer, to),
        b"SHAP" => transit::save_shapes(layer, to),
        b"XFER" => transit::save_transfers(data, to),
        b"TREE" => transit::save_trees(data, to),
        b"NOTE" => {
            let notes = net.notes();
            to.strings(notes.len(), notes.iter().map(|n| n.0.as_str()));
            to.strings(notes.len(), notes.iter().map(|n| n.1.as_str()));
        }
        b"SCEN" => transit::save_scenario(net.scenario(), to),
        b"NAME" => {
            let names = streets.names.as_ref();
            names.expect("a file with names").save(to);
        }
        b"ROAD" => {
            let features = streets.features.as_ref();
            features.expect("a file with road features").save(to);
        }
        b"CARH" => car().save_nodes(to),
        b"CARU" => car().sides()[0].save(to),
        b"CARD" => car().sides()[1].save(to),
        _ => unreachable!("a section of no version"),
    }
}

/// Write the sections of `net` to `out`, a block at a time (each section
/// is gone through twice, first for its length, so that none is ever held
/// whole as bytes), and return the header to put before them. `in_place`:
/// in version [`FORMAT_IN_PLACE`].
fn write_sections(
    net: &Network,
    in_place: bool,
    mut out: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> std::io::Result<[u8; HEADER]> {
    let streets = net.street();
    let (names, car) = (streets.names.is_some(), streets.car_hierarchy.is_some());
    let features = streets.features.is_some();
    let format = match in_place {
        true => FORMAT_IN_PLACE,
        // (the earlier versions, which peabiru 0.1.10 reads one of, have no
        // place to say that a network is for cars alone, or has features)
        false if car || streets.car_only || features => FORMAT_CAR,
        false if names => FORMAT_NAMES,
        false => FORMAT,
    };
    let flag = |there, flag| if there { flag } else { 0 };
    let flags = flag(streets.car_only, CAR_ONLY) | flag(features, ROAD_FEATURES);
    let tags = sections_of(format).expect("a version this crate reads");
    let mut sum = checksum_of(format);
    let mut payload = 0u64;
    let mut pass = |part: &[u8]| {
        sum.update(part);
        payload += part.len() as u64;
        out(part)
    };
    for tag in tags {
        let there = match tag {
            b"NAME" => names,
            b"ROAD" => features,
            b"CARH" | b"CARU" | b"CARD" => car,
            _ => true,
        };
        if !there {
            continue;
        }
        let mut count = |_: &[u8]| Ok(());
        let mut to = Sink::to(&mut count);
        section(net, tag, &mut to);
        let len = to.finish()?;
        pass(&section_header(*tag, len))?;
        let mut to = Sink::to(&mut pass);
        section(net, tag, &mut to);
        let written = to.finish()?;
        assert_eq!(written, len, "a section that changed while it was written");
    }
    let mut h = header(format, flags, payload);
    sum.update(&h[..56]);
    h[56..].copy_from_slice(&sum.value().to_le_bytes());
    Ok(h)
}

/// The version of peabiru-core that a header says wrote the file, if it is
/// one.
fn written_by(h: &[u8]) -> Option<&str> {
    let by = h[16..16 + VERSION_BYTES].split(|&b| b == 0).next()?;
    let by = std::str::from_utf8(by).ok()?;
    (!by.is_empty() && by.chars().all(|c| c.is_ascii_graphic())).then_some(by)
}

/// The header's fields, checked: a loader of the sections of the file's
/// version, the length of the sections and the checksum.
fn read_header(h: &[u8]) -> Result<(Loader, u64, u64), Bad> {
    if h.len() < HEADER || h[..8] != MAGIC {
        return Err(
            "not a saved peabiru network (it does not start with the signature of one)".to_string(),
        );
    }
    let word = |at: usize| u64::from_le_bytes(h[at..at + 8].try_into().expect("8 bytes"));
    let format = word(8) as u32;
    let Some(tags) = sections_of(format) else {
        let by = written_by(h).unwrap_or("of an unknown version");
        return Err(format!(
            "the network was saved in format {format} by peabiru {by}, and this peabiru ({}) \
             reads formats {FORMAT} to {FORMAT_IN_PLACE} only: build the network again and save it \
             with this version",
            crate::VERSION
        ));
    };
    let flags = (word(8) >> 32) as u32;
    let known = match format {
        FORMAT_CAR.. => CAR_ONLY | ROAD_FEATURES,
        _ => 0,
    };
    if flags & !known != 0 {
        return Err(damaged());
    }
    let loader = Loader {
        format,
        flags,
        tags,
        ..Loader::default()
    };
    Ok((loader, word(48), word(56)))
}

/// The version of peabiru-core that wrote a file starting with `h` (its
/// first 48 bytes at least), preceded by the format when it is not one
/// this crate reads; `None` for a file that is not a saved network.
pub(crate) fn header_version(h: &[u8]) -> Option<String> {
    if h.len() < 16 + VERSION_BYTES || h[..8] != MAGIC {
        return None;
    }
    let format = u32::from_le_bytes(h[8..12].try_into().expect("4 bytes"));
    if sections_of(format).is_none() {
        let by = &h[16..16 + VERSION_BYTES];
        let by = &by[..by.iter().position(|&b| b == 0).unwrap_or(by.len())];
        return Some(format!(
            "format {format}, {}",
            String::from_utf8_lossy(by).escape_debug()
        ));
    }
    let by = &h[16..16 + VERSION_BYTES];
    let by = &by[..by.iter().position(|&b| b == 0).unwrap_or(by.len())];
    Some(String::from_utf8_lossy(by).into_owned())
}

fn damaged() -> Bad {
    "the saved network is damaged (its checksum does not match its contents): build the network \
     again"
        .to_string()
}

fn cut_short() -> Bad {
    "the saved network is incomplete (the file ends before its announced length, or goes on \
     after it): save it again"
        .to_string()
}

/// A network being read, section by section.
#[derive(Default)]
struct Loader {
    format: u32,
    flags: u32,
    /// The sections of the file's version.
    tags: &'static [[u8; 4]],
    /// Sections read so far.
    done: usize,
    arrays: Option<street::Arrays>,
    adjacency: Option<street::Adjacency>,
    turns: Option<street::Turns>,
    index: Option<crate::street::link::EdgeIndex>,
    street: Option<crate::StreetNetwork>,
    car: Option<CarHierarchy>,
    feeds: Option<transit::Feeds>,
    stops: Option<transit::Stops>,
    services: Option<transit::Services>,
    patterns: Option<transit::Patterns>,
    layer: Option<crate::TransitLayer>,
    transfers: Option<Option<transit::Lists>>,
    data: Option<Option<crate::transit::matrix::TransitData>>,
    notes: Option<Vec<(String, String)>>,
    scenario: Option<crate::TransitScenarioSummary>,
}

impl Loader {
    /// Go past the next sections if the file may be without them.
    fn go_past(&mut self) -> bool {
        let next = self.tags.get(self.done);
        let n = next.map_or(0, |tag| may_lack(self.format, self.flags, tag));
        self.done += n;
        n > 0
    }

    /// The length of the body of the next section, from its header.
    fn expect(&mut self, head: &[u8]) -> Result<u64, Bad> {
        let not_expected = || inconsistent("a section that is not the one expected");
        let first = self.done;
        let other = |tag: &[u8; 4]| !head.starts_with(tag);
        while self.tags.get(self.done).is_some_and(other) && self.go_past() {}
        let tag = match self.tags.get(self.done) {
            Some(tag) => tag,
            None if self.done > first => return Err(not_expected()),
            None => return Err(cut_short()),
        };
        if head.len() != SECTION_HEADER || head[..4] != tag[..] || head[4..8] != [0; 4] {
            return Err(not_expected());
        }
        let len = u64::from_le_bytes(head[8..].try_into().expect("8 bytes"));
        if len % 8 != 0 {
            return Err(inconsistent(
                "a section that is not a whole number of words",
            ));
        }
        Ok(len)
    }

    /// Read the body of the next section, which `from` is.
    fn section(&mut self, from: &mut Source) -> Result<(), Bad> {
        // the sections come in order, so what a section needs of the
        // earlier ones is there
        let missing = || inconsistent("a section out of order");
        match self.tags.get(self.done).ok_or_else(cut_short)? {
            b"STRT" => self.arrays = Some(street::load_arrays(from)?),
            b"VERT" => self.arrays = Some(street::Arrays::load_vertices(from)?),
            b"EDGE" => self.arrays.as_mut().ok_or_else(missing)?.load_edges(from)?,
            b"GEOM" => self
                .arrays
                .as_mut()
                .ok_or_else(missing)?
                .load_geometry(from)?,
            b"ADJC" => {
                let arrays = self.arrays.as_ref().ok_or_else(missing)?;
                self.adjacency = Some(street::Adjacency::load(from, arrays)?);
            }
            b"SIDX" => {
                let n = self.arrays.as_ref().ok_or_else(missing)?.n_pairs();
                self.index = Some(street::load_index(from, n)?);
            }
            b"TURN" => {
                let n = self.arrays.as_ref().ok_or_else(missing)?.n_pairs();
                self.turns = Some(street::load_turns(from, 2 * n)?);
            }
            b"RULE" => {
                let (a, i) = (self.arrays.take(), self.index.take());
                let (a, i) = a.zip(i).ok_or_else(missing)?;
                self.street = Some(street::load_rules(a, i, from)?);
            }
            b"SLOP" => {
                let (a, i) = (self.arrays.take(), self.index.take());
                let (l, t) = (self.adjacency.take(), self.turns.take());
                let ((a, i), (l, t)) = a.zip(i).zip(l.zip(t)).ok_or_else(missing)?;
                self.street = Some(street::load_slopes(a, Some(l), i, t, from)?);
            }
            b"FEED" => self.feeds = Some(transit::load_feeds(from)?),
            b"STOP" => {
                let nv = self.street.as_ref().ok_or_else(missing)?.n_vertices();
                self.stops = Some(transit::load_stops(from, nv)?);
            }
            b"SERV" => self.services = Some(transit::load_services(from)?),
            b"PATT" => {
                let stops = self.stops.as_ref().ok_or_else(missing)?.n();
                let services = self.services.as_ref().ok_or_else(missing)?.n();
                self.patterns = Some(transit::load_patterns(from, stops, services)?);
            }
            b"SHAP" => {
                let parts = (
                    self.feeds.take().ok_or_else(missing)?,
                    self.stops.take().ok_or_else(missing)?,
                    self.services.take().ok_or_else(missing)?,
                    self.patterns.take().ok_or_else(missing)?,
                );
                self.layer = Some(transit::load_layer(
                    parts.0, parts.1, parts.2, parts.3, from,
                )?);
            }
            b"XFER" => {
                let n = self.layer.as_ref().ok_or_else(missing)?.n_stops();
                self.transfers = Some(transit::load_transfers(from, n)?);
            }
            b"TREE" => {
                let street = self.street.as_ref().ok_or_else(missing)?;
                let layer = self.layer.as_ref().ok_or_else(missing)?;
                let transfers = self.transfers.take().ok_or_else(missing)?;
                let data = transit::load_data(transfers, layer, street.n_vertices(), from)?;
                self.data = Some(data);
            }
            b"NOTE" => {
                let keys = from.strings_any("notes")?;
                let values = from.strings(keys.len(), "notes")?;
                from.end()?;
                if keys.windows(2).any(|w| w[0] >= w[1]) {
                    return Err("notes: keys out of order".to_string());
                }
                self.notes = Some(keys.into_iter().zip(values).collect());
            }
            b"SCEN" => self.scenario = Some(transit::load_scenario(from)?),
            b"NAME" => {
                let street = self.street.as_mut().ok_or_else(missing)?;
                street.names = Some(StreetNames::load(from, street.pair_from.len())?);
            }
            b"ROAD" => {
                if self.flags & ROAD_FEATURES == 0 {
                    return Err(inconsistent("road features that its header does not say"));
                }
                let street = self.street.as_mut().ok_or_else(missing)?;
                street.features = Some(RoadFeatures::load(from, street.pair_from.len())?);
            }
            b"CARH" => {
                let street = self.street.as_mut().ok_or_else(missing)?;
                self.car = Some(CarHierarchy::load_nodes(from, street)?);
            }
            b"CARU" => self.car.as_mut().ok_or_else(missing)?.load_up(from)?,
            b"CARD" => {
                let mut car = self.car.take().ok_or_else(missing)?;
                car.load_down(from)?;
                let street = self.street.as_mut().ok_or_else(missing)?;
                street.car_hierarchy = Some(Arc::new(car));
            }
            _ => return Err(cut_short()),
        }
        self.done += 1;
        Ok(())
    }

    /// The network, once every section of the file's version was read.
    fn finish(mut self) -> Result<Network, Bad> {
        while self.go_past() {}
        if self.done != self.tags.len() {
            return Err(cut_short());
        }
        let mut street = self.street.ok_or_else(cut_short)?;
        let layer = self.layer.ok_or_else(cut_short)?;
        street.car_only = self.flags & CAR_ONLY != 0;
        if street.car_only && !layer.feed_ids().is_empty() {
            return Err(inconsistent("public transport in a network for cars alone"));
        }
        Ok(Network::from_parts(
            street,
            layer,
            self.data.ok_or_else(cut_short)?,
            self.notes.ok_or_else(cut_short)?,
            self.scenario.ok_or_else(cut_short)?,
        ))
    }
}

fn inconsistent(what: &str) -> Bad {
    format!("the saved network is not consistent ({what}): build the network again")
}

/// The tables of a section name what is wrong with them; the message
/// says what to do about it.
fn in_section(e: Bad) -> Bad {
    if e.starts_with("the saved network") {
        e
    } else {
        inconsistent(&e)
    }
}

/// Whether the bytes are of the length that their header announces.
fn check_length(bytes: &[u8], payload: u64) -> Result<(), Bad> {
    if (bytes.len() - HEADER) as u64 != payload || payload % 8 != 0 {
        return Err(cut_short());
    }
    Ok(())
}

/// Whether the bytes of a file of version `format`, of the right length, have
/// this checksum.
fn check_sum(format: u32, bytes: &[u8], checksum: u64) -> Result<(), Bad> {
    let mut sum = checksum_of(format);
    sum.update(&bytes[HEADER..]);
    sum.update(&bytes[..56]);
    if sum.value() != checksum {
        return Err(damaged());
    }
    Ok(())
}

/// The network of `bytes`, whose header was read; `body` gives a section by
/// where it is.
fn from_sections<'a>(
    bytes: &[u8],
    mut loader: Loader,
    body: impl Fn(std::ops::Range<usize>) -> Option<Source<'a>>,
) -> Result<Network, Bad> {
    let mut at = HEADER;
    while at < bytes.len() {
        let start = at + SECTION_HEADER;
        let head = bytes.get(at..start).ok_or_else(cut_short)?;
        let len = usize::try_from(loader.expect(head)?).map_err(|_| cut_short())?;
        let end = start.checked_add(len).ok_or_else(cut_short)?;
        let mut from = body(start..end).ok_or_else(cut_short)?;
        loader.section(&mut from).map_err(in_section)?;
        at = end;
    }
    loader.finish()
}

fn from_bytes(bytes: &[u8]) -> Result<Network, Bad> {
    let (loader, payload, checksum) = read_header(bytes)?;
    check_length(bytes, payload)?;
    check_sum(loader.format, bytes, checksum)?;
    from_sections(bytes, loader, |range| bytes.get(range).map(Source::new))
}

/// The network of the bytes of `owner`, of version [`FORMAT_IN_PLACE`],
/// used where they are. Without `whole`, nothing is looked at that takes
/// time by the size of the streets; with it, everything is.
fn in_place(owner: &Owner, whole: bool) -> Result<Network, Bad> {
    let all = Held::all(owner);
    let bytes = all.bytes();
    let (loader, payload, checksum) = read_header(bytes)?;
    check_length(bytes, payload)?;
    if whole {
        check_sum(loader.format, bytes, checksum)?;
    }
    let mut net = from_sections(bytes, loader, |range| {
        all.get(range).map(|held| Source::held(held, whole))
    })?;
    if whole {
        check_steps(&net)?;
    }
    net.owner = Some(owner.clone());
    Ok(net)
}

/// The two things that reading a network whole does not look at.
fn check_steps(net: &Network) -> Result<(), Bad> {
    net.street().check_large_parts().map_err(in_section)?;
    match &net.street().car_hierarchy {
        Some(h) => h.check_steps(net.street()).map_err(in_section),
        None => Ok(()),
    }
}

/// A stream that keeps the checksum and the count of what is read from
/// it.
struct Summed<R> {
    from: R,
    sum: Checksum,
    /// The bytes of a word that is not whole yet.
    part: Vec<u8>,
    read: u64,
}

impl<R: std::io::Read> std::io::Read for Summed<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(buf)?;
        self.read += n as u64;
        let mut new = &buf[..n];
        if !self.part.is_empty() {
            let fill = new.len().min(8 - self.part.len());
            self.part.extend_from_slice(&new[..fill]);
            new = &new[fill..];
            if self.part.len() == 8 {
                self.sum.update(&self.part);
                self.part.clear();
            }
        }
        let whole = new.len() / 8 * 8;
        self.sum.update(&new[..whole]);
        self.part.extend_from_slice(&new[whole..]);
        Ok(n)
    }
}

/// Read a saved network from a stream, one section in memory at a time.
/// As in [`from_bytes`], a file of another length than it announces, or
/// whose checksum does not match, is reported as such, rather than by the
/// first table of it that makes no sense: after such a table the rest of
/// the stream is read through, and thrown away, to tell. `size` is that of
/// the file, 0 when it is not known.
fn from_reader(
    mut file: impl std::io::Read,
    size: u64,
) -> Result<Result<Network, Bad>, std::io::Error> {
    let mut h = Vec::new();
    file.by_ref().take(HEADER as u64).read_to_end(&mut h)?;
    let (mut loader, payload, checksum) = match read_header(&h) {
        Ok(x) => x,
        Err(e) => return Ok(Err(e)),
    };
    if payload % 8 != 0 {
        return Ok(Err(cut_short()));
    }
    let mut file = Summed {
        from: file,
        sum: checksum_of(loader.format),
        part: Vec::new(),
        read: 0,
    };
    let mut sections = || -> std::io::Result<Result<(), Bad>> {
        // as much of `n` bytes as the stream has (the buffer is of no more
        // than the file, whatever a length field announces, and grows with
        // what is read when that is not known or there is no such room;
        // growing takes twice the memory for a moment)
        let mut take = |n: u64| -> std::io::Result<Vec<u8>> {
            let mut buf = Vec::new();
            let _ = buf.try_reserve_exact(usize::try_from(n.min(size)).unwrap_or(0));
            file.by_ref().take(n).read_to_end(&mut buf)?;
            Ok(buf)
        };
        let mut left = payload;
        while left > 0 {
            let head = take(SECTION_HEADER as u64)?;
            let len = match loader.expect(&head) {
                Ok(len) if len <= left.saturating_sub(SECTION_HEADER as u64) => len,
                Ok(_) => return Ok(Err(cut_short())),
                Err(e) => return Ok(Err(e)),
            };
            let body = take(len)?;
            if body.len() as u64 != len {
                return Ok(Err(cut_short()));
            }
            left -= SECTION_HEADER as u64 + len;
            if let Err(e) = loader.section(&mut Source::new(&body)) {
                return Ok(Err(in_section(e)));
            }
        }
        Ok(Ok(()))
    };
    let read = sections()?;
    // the rest of the stream, if a section stopped the reading, and one
    // byte more than there should be
    let rest = (payload - file.read.min(payload)).saturating_add(1);
    std::io::copy(&mut file.by_ref().take(rest), &mut std::io::sink())?;
    if file.read != payload {
        return Ok(Err(cut_short()));
    }
    file.sum.update(&h[..56]);
    if file.sum.value() != checksum {
        return Ok(Err(damaged()));
    }
    Ok(read.and_then(|()| loader.finish()))
}

impl Network {
    /// The network as bytes, to keep and give to [`Network::from_bytes`]
    /// later instead of building the network again: the streets, the
    /// public transport and the walking tables between them (whose
    /// computation is most of a build), and the street names and the
    /// hierarchy of the car trips if it was built with them
    /// ([`BuildOptions::street_names`](crate::BuildOptions::street_names),
    /// [`BuildOptions::car_hierarchy`](crate::BuildOptions::car_hierarchy)),
    /// in peabiru's own format. Saving the same network twice gives the
    /// same bytes.
    ///
    /// A network with a car hierarchy, for cars alone
    /// ([`BuildOptions::car_only`](crate::BuildOptions::car_only)) or with
    /// road features
    /// ([`BuildOptions::road_features`](crate::BuildOptions::road_features))
    /// is written in format 3, one with street names alone in format 2, and any
    /// other in format 1, the only one that peabiru 0.1.10 and earlier read.
    /// [`Network::to_mappable_bytes`] writes format 4, which is used without
    /// being read whole.
    ///
    /// The contraction hierarchies of the matrices and the grid links that earlier calls left
    /// in the network are not saved; a network read back makes them again
    /// when it first needs them, as one just built does.
    ///
    /// [`Network::save`] writes the same bytes to a file without holding
    /// them all in memory.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.bytes(false)
    }

    /// The network as bytes that [`Network::open_bytes`] uses where they
    /// are, without copying the streets, their names or the hierarchy of the
    /// car trips: what [`Network::save_mappable`] writes to a file (format
    /// 4). [`Network::from_bytes`] reads them too, as any saved network.
    pub fn to_mappable_bytes(&self) -> Vec<u8> {
        self.bytes(true)
    }

    fn bytes(&self, in_place: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; HEADER];
        let h = write_sections(self, in_place, |part| {
            bytes.extend_from_slice(part);
            Ok(())
        })
        .expect("writing to memory does not fail");
        bytes[..HEADER].copy_from_slice(&h);
        bytes
    }

    /// The network [`Network::to_bytes`] or [`Network::save`] wrote: it
    /// gives the same results as the network that was saved, in every
    /// function.
    ///
    /// The bytes are checked before they are used: an error, never a
    /// panic or a network that fails later, for bytes that are not a
    /// saved network, that were written in another version of the format
    /// (the message names both versions and says to build the network
    /// again: the format may change from one release of peabiru to the
    /// next, and a file is read only by a version that knows its format:
    /// this one reads formats 1 to 4), that are cut short, or whose
    /// contents do not match their checksum or are not consistent.
    pub fn from_bytes(bytes: &[u8]) -> Result<Network, NetworkError> {
        from_bytes(bytes).map_err(|e| NetworkError::saved(None, e))
    }

    /// Write the network to a file, to read back with [`Network::load`]
    /// instead of building it again (see [`Network::to_bytes`] for what
    /// is saved). The file is created, or replaced if it exists; it is
    /// written a block at a time, so that saving takes hardly any memory
    /// besides the network itself. The network is written to a temporary
    /// file beside `path` and renamed over it when complete, so that a
    /// save that fails or is interrupted leaves no incomplete file under
    /// that name, and a file that was there stays as it was. An error
    /// names the file.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), NetworkError> {
        self.save_as(path.as_ref(), false)
    }

    /// Write the network to a file that [`Network::open`] maps into memory
    /// and uses where it is, in a time that does not grow with the streets:
    /// for a device that opens the network of a whole country, of which a
    /// trip needs a small part. The file is written as [`Network::save`]
    /// writes its own, in format 4: the same data and some of what
    /// [`Network::load`] otherwise works out (which edges leave and enter
    /// each vertex, on which edges turn restrictions start), so it is
    /// somewhat larger. [`Network::load`] reads it whole, as any saved
    /// network.
    pub fn save_mappable(&self, path: impl AsRef<Path>) -> Result<(), NetworkError> {
        self.save_as(path.as_ref(), true)
    }

    fn save_as(&self, path: &Path, in_place: bool) -> Result<(), NetworkError> {
        static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        // Beside the target, so that the rename stays within one file
        // system. The file is created only if nothing has that name (a
        // name already taken, link or file, is never written through):
        // the process id and a counter keep concurrent saves apart, and
        // another name is tried when one is taken.
        let create = || -> std::io::Result<(std::fs::File, std::path::PathBuf)> {
            let mut taken = None;
            for _ in 0..64 {
                let mut name = path.file_name().unwrap_or_default().to_os_string();
                name.push(format!(
                    ".{}-{}.part",
                    std::process::id(),
                    SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ));
                let part = path.with_file_name(name);
                let made = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&part);
                match made {
                    Ok(file) => return Ok((file, part)),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => taken = Some(e),
                    Err(e) => return Err(e),
                }
            }
            Err(taken.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into()))
        };
        // only a file this call created is ever removed
        let (mut file, part) = create().map_err(|e| in_file(path, e))?;
        let mut write = || -> std::io::Result<()> {
            file.write_all(&[0u8; HEADER])?;
            let h = write_sections(self, in_place, |part| file.write_all(part))?;
            file.seek(std::io::SeekFrom::Start(0))?;
            file.write_all(&h)?;
            file.sync_all()
        };
        let done = write();
        drop(file);
        done.and_then(|()| std::fs::rename(&part, path))
            .map_err(|e| {
                let _ = std::fs::remove_file(&part);
                in_file(path, e)
            })
    }

    /// Read a network from a file [`Network::save`] wrote (see
    /// [`Network::from_bytes`] for what is checked and when it is
    /// refused). The file is read section by section, so that loading
    /// takes little memory besides the network itself. An error names the
    /// file.
    pub fn load(path: impl AsRef<Path>) -> Result<Network, NetworkError> {
        let path = path.as_ref();
        let file = std::fs::File::open(path).map_err(|e| in_file(path, e))?;
        let size = file.metadata().map_or(0, |m| m.len());
        read_whole(path, file, size)
    }

    /// Open a file that [`Network::save_mappable`] wrote without reading it
    /// whole: the file is mapped into memory, and the streets, their names
    /// and the hierarchy of the car trips are used where they are in it, so
    /// that opening takes the same few milliseconds whatever their size, and
    /// a call reads the parts of the file it needs. The system keeps these
    /// in memory while there is room and drops them when there is not. The
    /// network gives the same results as one read with [`Network::load`], in
    /// every function. Its public transport, if it has any, is read into
    /// memory and checked here, in a time that grows with it.
    ///
    /// Only the header, the kinds and lengths of the sections and the sizes
    /// of their tables are checked. A file that was damaged may still open,
    /// and calls on it may then give an error, a wrong answer or a panic
    /// (never a read of memory outside of the file): [`Network::verify`]
    /// checks it whole, and is worth calling once after a file is copied or
    /// downloaded. **The file must not be written to or cut short while the
    /// network, or any derived from it, is in use:** the results are then
    /// anything, and on most systems reading a part that is gone ends the
    /// process. To replace a file in use, write the new one beside it and
    /// rename it over the old, as [`Network::save`] does.
    ///
    /// A function that changes a network works on a copy of the arrays it
    /// changes, in memory, and never writes to the file.
    ///
    /// A file of another format is read as [`Network::load`] does, and so is
    /// any file where files are not mapped: on Windows, in WebAssembly and
    /// on 32-bit systems.
    pub fn open(path: impl AsRef<Path>) -> Result<Network, NetworkError> {
        let path = path.as_ref();
        let io = |e| in_file(path, e);
        let mut file = std::fs::File::open(path).map_err(io)?;
        let meta = file.metadata().map_err(io)?;
        // (a pipe has no length and is read from once)
        if !meta.is_file() {
            return read_whole(path, file, 0);
        }
        let size = meta.len();
        let start = next(&mut file, 12).map_err(io)?;
        if start.starts_with(&MAGIC) && start[8..] == IN_PLACE_BYTES {
            if let Some(mapped) = map::map(&file, size) {
                let owner = mapped.map_err(io)?;
                return in_place(&owner, false).map_err(|e| NetworkError::saved(Some(path), e));
            }
        }
        file.rewind().map_err(io)?;
        read_whole(path, file, size)
    }

    /// [`Network::open`] for bytes that are in memory already, or that the
    /// caller mapped: `bytes` is kept as long as the network, or any derived
    /// from it, is, and the streets, their names and the hierarchy of the
    /// car trips are used where they are in it. It is anything that gives
    /// its bytes: a `Vec<u8>`, a `&'static [u8]`, a memory-mapped file of
    /// another crate, or a type of the caller's own around memory that
    /// another language holds.
    ///
    /// The bytes are those of [`Network::to_mappable_bytes`], and are
    /// checked as [`Network::open`] checks a file. Its tables are aligned to
    /// 8 bytes from their start: when `bytes` itself does not start at such
    /// an address, a table whose numbers need more is copied, so the network
    /// works all the same and takes the memory of one read whole. Bytes of
    /// another format are read as [`Network::from_bytes`] does, and not kept.
    pub fn open_bytes(
        bytes: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> Result<Network, NetworkError> {
        let owner = Owner::new(bytes);
        let b = owner.bytes();
        let done = match b.starts_with(&MAGIC) && b.get(8..12) == Some(&IN_PLACE_BYTES) {
            true => in_place(&owner, false),
            false => from_bytes(b),
        };
        done.map_err(|e| NetworkError::saved(None, e))
    }

    /// Check whole the saved network that this one was opened from
    /// ([`Network::open`], [`Network::open_bytes`]): that its checksum is
    /// that of its bytes, that every number in it that stands for a street,
    /// a vertex, a name or a place in a table is one that is there, that
    /// what is worked out from the streets and saved with them (the edges of
    /// each vertex, where turn restrictions start) is what they give, that the
    /// lists of turn restrictions agree with each other, and that the
    /// hierarchy of the car trips leads along the streets, in their seconds.
    /// The error says what is wrong. It reads all of the file: some seconds
    /// for a large country.
    ///
    /// This finds damage: what a copy, a download or a disk did to the file
    /// changes its checksum, and a network that passes then gives the results
    /// of the one that was saved. It cannot tell a file made up on purpose,
    /// whose numbers agree with each other and with a checksum worked out for
    /// them, from one that a build made, and the results of such a file may be
    /// wrong: with arcs taken out of its hierarchy, for one, car trips are
    /// slower than the fastest, or not found. Whoever distributes network
    /// files should publish a cryptographic hash of them (such as SHA-256) or
    /// sign them, and whoever receives one should check that.
    ///
    /// Of a network derived from the opened one, the file is checked, not
    /// what was changed. One that was built, or read whole, had all this
    /// checked or made then, but for the last point, which is checked here.
    pub fn verify(&self) -> Result<(), NetworkError> {
        match &self.owner {
            Some(owner) => in_place(owner, true).map(|_| ()),
            None => check_steps(self),
        }
        .map_err(|e| NetworkError::saved(None, e))
    }
}

/// The next `n` bytes of a file, or as many as it has.
fn next(file: &mut std::fs::File, n: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(n).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The work of [`Network::load`], from the start of the file.
fn read_whole(path: &Path, file: std::fs::File, size: u64) -> Result<Network, NetworkError> {
    match from_reader(file, size) {
        Ok(Ok(network)) => Ok(network),
        Ok(Err(e)) => Err(NetworkError::saved(Some(path), e)),
        Err(e) => Err(in_file(path, e)),
    }
}

/// The sections of a file, by their headers alone.
pub(crate) fn contents(path: &Path) -> Result<crate::unstable::SavedNetwork, NetworkError> {
    use crate::unstable::{SavedNetwork, SavedSection};
    let io = |e| in_file(path, e);
    let bad = |e| NetworkError::saved(Some(path), e);
    let mut file = std::fs::File::open(path).map_err(io)?;
    let size = file.metadata().map_err(io)?.len();
    let h = next(&mut file, HEADER as u64).map_err(io)?;
    let (mut loader, payload, _) = read_header(&h).map_err(bad)?;
    if size - HEADER as u64 != payload {
        return Err(bad(cut_short()));
    }
    let mut sections = Vec::new();
    let mut at = HEADER as u64;
    while at < size {
        file.seek(std::io::SeekFrom::Start(at)).map_err(io)?;
        let n = SECTION_HEADER as u64;
        let head = next(&mut file, n).map_err(io)?;
        let len = loader.expect(&head).map_err(bad)?;
        let bytes = len.checked_add(n).filter(|&b| b <= size - at);
        let bytes = bytes.ok_or_else(|| bad(cut_short()))?;
        let tag = &loader.tags[loader.done];
        sections.push(SavedSection {
            tag: tag.iter().map(|&b| b as char).collect(),
            what: what_is(tag),
            bytes,
        });
        loader.done += 1;
        at += bytes;
    }
    Ok(SavedNetwork {
        format: loader.format,
        version: written_by(&h).unwrap_or("").to_string(),
        car_only: loader.flags & CAR_ONLY != 0,
        sections,
    })
}

fn in_file(path: &Path, e: std::io::Error) -> NetworkError {
    NetworkError::io(std::io::Error::new(
        e.kind(),
        format!("{}: {e}", path.display()),
    ))
}

#[cfg(test)]
mod tests;

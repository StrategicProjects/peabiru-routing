//! Saving a built network and reading it back ([`Network::save`],
//! [`Network::load`], [`Network::to_bytes`], [`Network::from_bytes`]).
//!
//! # The format (versions 1 to 3)
//!
//! Little-endian throughout. A header of 64 bytes:
//!
//! | bytes | |
//! |---|---|
//! | 0..8 | the signature `\x89PEABIRU` |
//! | 8..12 | the format version, `u32` |
//! | 12..16 | zero |
//! | 16..48 | the version of peabiru-core that wrote the file, UTF-8, padded with zeros |
//! | 48..56 | the length of everything after the header, `u64` |
//! | 56..64 | the checksum, `u64` |
//!
//! then the sections, each a header of 16 bytes (a tag of four ASCII
//! letters, four zero bytes, the length of its body as `u64`) and its
//! body, a whole number of 8-byte words. The checksum (64-bit FNV-1a over
//! 8-byte words) is that of everything after the header followed by the
//! header's first 56 bytes, so it covers every byte of the file but
//! itself. The sections, in this order:
//!
//! | tag | |
//! |---|---|
//! | `STRT` | street vertices and edges |
//! | `SIDX` | the spatial index of the street edges |
//! | `RULE` | turn restrictions, the elevation model, slope factors |
//! | `FEED` | the GTFS feeds and what loading them found |
//! | `STOP` | transit stops |
//! | `SERV` | services (calendars) |
//! | `PATT` | routes, trip patterns, trips and their times |
//! | `SHAP` | shapes and the stops' places along them |
//! | `XFER` | transfers between stops |
//! | `TREE` | the streets reached on foot from each stop |
//! | `NOTE` | the caller's notes ([`Network::set_note`]) |
//! | `SCEN` | the summary of the scenarios the network was derived with |
//! | `NAME` | version 2, and version 3 when it has them: the names of the streets |
//! | `CARH`, `CARU`, `CARD` | version 3 only: the hierarchy of the car trips: its nodes, and the arcs up and down |
//!
//! A network built with neither street names
//! ([`BuildOptions::street_names`](crate::BuildOptions::street_names)) nor
//! a car hierarchy
//! ([`BuildOptions::car_hierarchy`](crate::BuildOptions::car_hierarchy)) is
//! written in version 1, the first twelve sections; one with names alone in
//! version 2, the same twelve and `NAME`; and one with a car hierarchy in
//! version 3, the twelve, `NAME` if the network has names, and the last
//! three. All are read; a file with other sections than those of its version is
//! refused.
//!
//! A table of numbers is its length (`u64`) and its values in bulk,
//! padded with zeros to a multiple of 8 bytes; lists of lists are a table
//! of offsets and the items end to end; texts are a table of offsets and
//! their UTF-8 bytes (see [`io`]). What each section holds is in
//! `street/saved.rs`, `street/names.rs`, `street/car_hierarchy/saved.rs`
//! and `transit/saved.rs`.
//!
//! # Reading
//!
//! Reading trusts nothing: the signature, the version, the lengths and
//! the checksum are checked, every length against the bytes that are
//! there before anything is allocated from it, and every index against
//! the table it points into, so that a file that is cut short, damaged or
//! made up gives an error and never a network that fails later.

pub(crate) mod cache;
pub(crate) mod io;

use crate::street::car_hierarchy::CarHierarchy;
use crate::street::names::StreetNames;
use crate::street::saved as street;
use crate::transit::saved as transit;
use crate::{Network, NetworkError};
use io::{Bad, Checksum, Sink, Source};
use std::io::{Read as _, Seek as _, Write as _};
use std::path::Path;

const MAGIC: [u8; 8] = *b"\x89PEABIRU";
/// The versions of the format this crate writes and reads: of a network
/// without street names, of one with them, and of one with a car
/// hierarchy, with names or without.
const FORMAT: u32 = 1;
const FORMAT_NAMES: u32 = 2;
const FORMAT_CAR: u32 = 3;
const HEADER: usize = 64;
const SECTION_HEADER: usize = 16;
/// Bytes of the header kept for the version of the crate.
const VERSION_BYTES: usize = 32;

/// The sections, in the order of the file.
const TAGS: [[u8; 4]; 16] = [
    *b"STRT", *b"SIDX", *b"RULE", *b"FEED", *b"STOP", *b"SERV", *b"PATT", *b"SHAP", *b"XFER",
    *b"TREE", *b"NOTE", *b"SCEN", *b"NAME", *b"CARH", *b"CARU", *b"CARD",
];
/// The place of `NAME` in [`TAGS`]: the one section a file of version
/// [`FORMAT_CAR`] may not have.
const NAMES: usize = 12;

/// The sections of a file of version `format`, `None` for a version this
/// crate does not read.
fn sections_of(format: u32) -> Option<&'static [[u8; 4]]> {
    match format {
        FORMAT => Some(&TAGS[..NAMES]),
        FORMAT_NAMES => Some(&TAGS[..=NAMES]),
        FORMAT_CAR => Some(&TAGS),
        _ => None,
    }
}

/// The header of a file of version `format` whose sections take `payload`
/// bytes, without its checksum (the last 8 bytes, zero here).
fn header(format: u32, payload: u64) -> [u8; HEADER] {
    let mut h = [0u8; HEADER];
    h[..8].copy_from_slice(&MAGIC);
    h[8..12].copy_from_slice(&format.to_le_bytes());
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

/// Write the body of section `i` of `net` to `to`.
fn section(net: &Network, i: usize, to: &mut Sink) {
    let (layer, data) = (net.layer(), net.transit_pair().map(|p| p.1));
    match i {
        0 => street::save_arrays(net.street(), to),
        1 => street::save_index(net.street(), to),
        2 => street::save_rules(net.street(), to),
        3 => transit::save_feeds(layer, to),
        4 => transit::save_stops(layer, to),
        5 => transit::save_services(layer, to),
        6 => transit::save_patterns(layer, to),
        7 => transit::save_shapes(layer, to),
        8 => transit::save_transfers(data, to),
        9 => transit::save_trees(data, to),
        10 => {
            let notes = net.notes();
            to.strings(notes.len(), notes.iter().map(|n| n.0.as_str()));
            to.strings(notes.len(), notes.iter().map(|n| n.1.as_str()));
        }
        11 => transit::save_scenario(net.scenario(), to),
        NAMES => {
            let names = net.street().names.as_ref();
            names.expect("a version with names").save(to);
        }
        13..=15 => {
            let h = net.street().car_hierarchy.as_ref();
            let h = h.expect("a version with a car hierarchy");
            match i {
                13 => h.save_nodes(to),
                _ => h.sides()[i - 14].save(to),
            }
        }
        _ => unreachable!("sixteen sections"),
    }
}

/// Write the sections of `net` to `out`, a block at a time (each section
/// is gone through twice, first for its length, so that none is ever held
/// whole as bytes), and return the header to put before them.
fn write_sections(
    net: &Network,
    mut out: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> std::io::Result<[u8; HEADER]> {
    let names = net.street().names.is_some();
    let format = match (&net.street().car_hierarchy, names) {
        (None, false) => FORMAT,
        (None, true) => FORMAT_NAMES,
        (Some(_), _) => FORMAT_CAR,
    };
    let tags = sections_of(format).expect("a version this crate reads");
    let mut sum = Checksum::new();
    let mut payload = 0u64;
    let mut pass = |part: &[u8]| {
        sum.update(part);
        payload += part.len() as u64;
        out(part)
    };
    for (i, &tag) in tags.iter().enumerate() {
        if i == NAMES && !names {
            continue;
        }
        let mut count = |_: &[u8]| Ok(());
        let mut to = Sink::to(&mut count);
        section(net, i, &mut to);
        let len = to.finish()?;
        pass(&section_header(tag, len))?;
        let mut to = Sink::to(&mut pass);
        section(net, i, &mut to);
        let written = to.finish()?;
        assert_eq!(written, len, "a section that changed while it was written");
    }
    let mut h = header(format, payload);
    sum.update(&h[..56]);
    h[56..].copy_from_slice(&sum.value().to_le_bytes());
    Ok(h)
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
        let by = &h[16..16 + VERSION_BYTES];
        let by = &by[..by.iter().position(|&b| b == 0).unwrap_or(by.len())];
        let by = match std::str::from_utf8(by) {
            Ok(v) if !v.is_empty() && v.chars().all(|c| c.is_ascii_graphic()) => v,
            _ => "of an unknown version",
        };
        return Err(format!(
            "the network was saved in format {format} by peabiru {by}, and this peabiru ({}) \
             reads formats {FORMAT} to {FORMAT_CAR} only: build the network again and save it \
             with this version",
            crate::VERSION
        ));
    };
    if word(8) >> 32 != 0 {
        return Err(damaged());
    }
    let loader = Loader {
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
    let format = u64::from_le_bytes(h[8..16].try_into().expect("8 bytes"));
    if !u32::try_from(format).is_ok_and(|f| sections_of(f).is_some()) {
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
    /// The sections of the file's version.
    tags: &'static [[u8; 4]],
    /// Sections read so far.
    done: usize,
    arrays: Option<street::Arrays>,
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
    /// The length of the body of the next section, from its header.
    fn expect(&mut self, head: &[u8]) -> Result<u64, Bad> {
        let car = TAGS[NAMES + 1];
        if self.done == NAMES && self.tags.get(NAMES + 1) == Some(&car) && head.starts_with(&car) {
            self.done += 1; // a car hierarchy and no names
        }
        let tag = self.tags.get(self.done).ok_or_else(cut_short)?;
        if head.len() != SECTION_HEADER || head[..4] != tag[..] || head[4..8] != [0; 4] {
            return Err(inconsistent("a section that is not the one expected"));
        }
        let len = u64::from_le_bytes(head[8..].try_into().expect("8 bytes"));
        if len % 8 != 0 {
            return Err(inconsistent(
                "a section that is not a whole number of words",
            ));
        }
        Ok(len)
    }

    /// Read the body of the next section.
    fn section(&mut self, body: &[u8]) -> Result<(), Bad> {
        let from = &mut Source::new(body);
        // the sections come in order, so what a section needs of the
        // earlier ones is there
        let missing = || inconsistent("a section out of order");
        match self.done {
            0 => self.arrays = Some(street::load_arrays(from)?),
            1 => {
                let n = self.arrays.as_ref().ok_or_else(missing)?.n_pairs();
                self.index = Some(street::load_index(from, n)?);
            }
            2 => {
                let (a, i) = (self.arrays.take(), self.index.take());
                let (a, i) = a.zip(i).ok_or_else(missing)?;
                self.street = Some(street::load_network(a, i, from)?);
            }
            3 => self.feeds = Some(transit::load_feeds(from)?),
            4 => {
                let nv = self.street.as_ref().ok_or_else(missing)?.n_vertices();
                self.stops = Some(transit::load_stops(from, nv)?);
            }
            5 => self.services = Some(transit::load_services(from)?),
            6 => {
                let stops = self.stops.as_ref().ok_or_else(missing)?.n();
                let services = self.services.as_ref().ok_or_else(missing)?.n();
                self.patterns = Some(transit::load_patterns(from, stops, services)?);
            }
            7 => {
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
            8 => {
                let n = self.layer.as_ref().ok_or_else(missing)?.n_stops();
                self.transfers = Some(transit::load_transfers(from, n)?);
            }
            9 => {
                let street = self.street.as_ref().ok_or_else(missing)?;
                let layer = self.layer.as_ref().ok_or_else(missing)?;
                let transfers = self.transfers.take().ok_or_else(missing)?;
                let data = transit::load_data(transfers, layer, street.n_vertices(), from)?;
                self.data = Some(data);
            }
            10 => {
                let keys = from.strings_any("notes")?;
                let values = from.strings(keys.len(), "notes")?;
                from.end()?;
                if keys.windows(2).any(|w| w[0] >= w[1]) {
                    return Err("notes: keys out of order".to_string());
                }
                self.notes = Some(keys.into_iter().zip(values).collect());
            }
            11 => self.scenario = Some(transit::load_scenario(from)?),
            NAMES => {
                let street = self.street.as_mut().ok_or_else(missing)?;
                street.names = Some(StreetNames::load(from, street.pair_from.len())?);
            }
            13 => {
                let street = self.street.as_mut().ok_or_else(missing)?;
                self.car = Some(CarHierarchy::load_nodes(from, street)?);
            }
            14 => self.car.as_mut().ok_or_else(missing)?.load_up(from)?,
            15 => {
                let mut car = self.car.take().ok_or_else(missing)?;
                car.load_down(from)?;
                let street = self.street.as_mut().ok_or_else(missing)?;
                street.car_hierarchy = Some(std::sync::Arc::new(car));
            }
            _ => return Err(cut_short()),
        }
        self.done += 1;
        Ok(())
    }

    /// The network, once every section of the file's version was read.
    fn finish(self) -> Result<Network, Bad> {
        if self.done != self.tags.len() {
            return Err(cut_short());
        }
        Ok(Network::from_parts(
            self.street.ok_or_else(cut_short)?,
            self.layer.ok_or_else(cut_short)?,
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

fn from_bytes(bytes: &[u8]) -> Result<Network, Bad> {
    let (mut loader, payload, checksum) = read_header(bytes)?;
    let rest = &bytes[HEADER..];
    if rest.len() as u64 != payload || payload % 8 != 0 {
        return Err(cut_short());
    }
    let mut sum = Checksum::new();
    sum.update(rest);
    sum.update(&bytes[..56]);
    if sum.value() != checksum {
        return Err(damaged());
    }
    let mut at = 0usize;
    while at < rest.len() {
        let head = rest.get(at..at + SECTION_HEADER).ok_or_else(cut_short)?;
        let len = usize::try_from(loader.expect(head)?).map_err(|_| cut_short())?;
        at += SECTION_HEADER;
        let end = at.checked_add(len).ok_or_else(cut_short)?;
        let body = rest.get(at..end).ok_or_else(cut_short)?;
        loader.section(body).map_err(in_section)?;
        at = end;
    }
    loader.finish()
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
        sum: Checksum::new(),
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
            if let Err(e) = loader.section(&body) {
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
    /// A network with a car hierarchy is written in format 3, one with
    /// street names alone in format 2, and any other in format 1, the only
    /// one that peabiru 0.1.10 and earlier read.
    ///
    /// The contraction hierarchies of the matrices and the grid links that earlier calls left
    /// in the network are not saved; a network read back makes them again
    /// when it first needs them, as one just built does.
    ///
    /// [`Network::save`] writes the same bytes to a file without holding
    /// them all in memory.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = vec![0u8; HEADER];
        let h = write_sections(self, |part| {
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
    /// this one reads formats 1 to 3), that are cut short, or whose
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
        static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = path.as_ref();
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
            let h = write_sections(self, |part| file.write_all(part))?;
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
        match from_reader(file, size) {
            Ok(Ok(network)) => Ok(network),
            Ok(Err(e)) => Err(NetworkError::saved(Some(path), e)),
            Err(e) => Err(in_file(path, e)),
        }
    }
}

fn in_file(path: &Path, e: std::io::Error) -> NetworkError {
    NetworkError::io(std::io::Error::new(
        e.kind(),
        format!("{}: {e}", path.display()),
    ))
}

#[cfg(test)]
mod tests;

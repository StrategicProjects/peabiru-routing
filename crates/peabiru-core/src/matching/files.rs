//! Traces from GPX, KML and GeoJSON files ([`read_traces`]).

use super::geojson::geojson;
use super::xml::{bad, shown, Bad, Piece, Reader};
use super::Trace;
use crate::RouteError;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The traces of a GPX, a KML or a GeoJSON file, told apart by its name
/// (`.gpx`, `.kml`, `.geojson` or `.json`, in capitals or not), in the order
/// of the file.
///
/// - GPX: each segment (`trkseg`) of each track (`trk`) is a trace, and so is
///   each route (`rte`). Waypoints alone (`wpt`) are not, and what is inside
///   `extensions` is not read.
/// - KML: each `LineString` is a trace, those of a `MultiGeometry` one each,
///   and so is each `gx:Track`. Points and polygons are not.
/// - GeoJSON: each `LineString` is a trace, and so is each line of a
///   `MultiLineString`, of a feature, of a `GeometryCollection` or alone.
///   Points and polygons are not. The coordinates are longitude and
///   latitude in WGS 84, or those of the system that the `crs` of the
///   document names, which are converted to it: x and then y (longitude and
///   latitude, or easting and northing), whatever the order of its axes in
///   the EPSG registry.
///
/// The id of a trace ([`Trace::id`]) is the `name` of its track, route or
/// `Placemark`, or the first that its GeoJSON feature has of `trace_id` and
/// `id` in the properties, its own `id` and the property `name` (a text or a
/// number). That is when no other of the file has the same; else it is the
/// number of that track, route, placemark or feature (of those with lines)
/// in the file, from 1. The second trace of the same one has `/2` after it,
/// the third `/3`. When that would give two traces the same id, all go by
/// number.
///
/// Heights and times are not read: the durations of a matched trace are
/// those of the network. A segment without points is no trace.
///
/// [`RouteError::Invalid`], with the file and the byte (from 1), for a text
/// that is not well-formed XML or JSON in UTF-8, one with a document type
/// declaration, an id with a NUL character, or a point without a latitude and a longitude in degrees;
/// for GeoJSON with a `crs` other than `CRS84` and those listed below, one
/// given by a link included, which is not followed, or with a member that is
/// read twice in an object; for a name of so many lines that their ids would
/// have more than 64 MB of it; for a file with no trace; and for any other kind
/// of file, a KMZ among them, which has to be unzipped first.
///
/// The systems of a `crs`, by their EPSG codes: 4326 (WGS 84), 4674 (SIRGAS
/// 2000), 4618 (SAD69), 4225 (Corrego Alegre 1970-72), the UTM zones
/// 32601-32660 and 32701-32760 (WGS 84), 31965-31985, 6210, 6211 and 5396
/// (SIRGAS 2000), 29168-29172 and 29187-29195 (SAD69) and 22521-22525
/// (Corrego Alegre), 5880 (SIRGAS 2000 / Brazil Polyconic) and 3857 (WGS 84 /
/// Pseudo-Mercator). The places of SAD69 are moved to WGS 84 by the
/// geocentric translation of EPSG:15485 (`-67.35, 3.88, -38.22` metres), as
/// PROJ moves them in Brazil.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// for trace in peabiru_core::read_traces("ride.gpx")? {
///     println!("{}: {} points", trace.id, trace.points.len());
/// }
/// # Ok(())
/// # }
/// ```
pub fn read_traces(path: impl AsRef<Path>) -> Result<Vec<Trace>, RouteError> {
    Ok(read_with_note(path.as_ref())?.0)
}

/// [`read_traces`] of the bytes of a file called `name`, for callers without
/// a file system. The name says what they are and is in the messages.
pub fn traces_from_bytes(name: &str, bytes: &[u8]) -> Result<Vec<Trace>, RouteError> {
    Ok(from_bytes_with_note(name, bytes)?.0)
}

/// [`read_traces`], and a warning for who asked if geometries of a GeoJSON
/// file are left out.
pub(crate) fn read_with_note(path: &Path) -> Result<(Vec<Trace>, Option<String>), RouteError> {
    let name = path.to_string_lossy();
    format_of(&name)?;
    from_bytes_with_note(&name, &bytes_of(path, &name)?)
}

/// [`read_with_note`], and the points of `.csv` files ([`csv`](super::csv)).
pub(crate) fn read_points_too(path: &Path) -> Result<(Vec<Trace>, Option<String>), RouteError> {
    let extension = path.extension().and_then(|e| e.to_str());
    if !extension.is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
        return read_with_note(path);
    }
    let name = path.to_string_lossy();
    Ok((super::csv::csv(&name, &bytes_of(path, &name)?)?, None))
}

fn bytes_of(path: &Path, name: &str) -> Result<Vec<u8>, RouteError> {
    std::fs::read(path)
        .map_err(|e| RouteError::Invalid(format!("{name}: the file cannot be read: {e}")))
}

/// [`read_with_note`] of the bytes of a file.
pub(crate) fn from_bytes_with_note(
    name: &str,
    bytes: &[u8],
) -> Result<(Vec<Trace>, Option<String>), RouteError> {
    let format = format_of(name)?;
    let is_xml = !matches!(format, Format::GeoJson);
    if is_xml && bytes.starts_with(b"PK\x03\x04") {
        return Err(RouteError::Invalid(format!("{name}: {ZIPPED}")));
    }
    let (bytes, start) = without_bom(bytes);
    let read = || match format {
        Format::Gpx => Ok((gpx(xml(bytes)?)?, 0)),
        Format::Kml => Ok((kml(xml(bytes)?)?, 0)),
        Format::GeoJson => geojson(utf8(bytes)?),
    };
    let (groups, others) = read().map_err(|b: Bad| {
        let at = b.at + start + 1;
        RouteError::Invalid(format!("{name}: byte {at}: {}", b.why))
    })?;
    let traces = with_ids(groups).map_err(|e| RouteError::Invalid(format!("{name}: {e}")))?;
    if traces.is_empty() {
        let what = match format {
            Format::Gpx => "tracks or routes with points (waypoints alone are not a trace)",
            Format::Kml => "lines or tracks with points",
            Format::GeoJson => "lines with points (LineString, MultiLineString)",
        };
        return Err(RouteError::Invalid(format!("{name}: there are no {what}")));
    }
    let note = (others > 0)
        .then(|| format!("{others} geometry(ies) of {name} other than lines are left out."));
    Ok((traces, note))
}

const ZIPPED: &str = "a KMZ (a zipped file) is not read: unzip it and give the .kml inside";

#[derive(Clone, Copy)]
enum Format {
    Gpx,
    Kml,
    GeoJson,
}

fn format_of(name: &str) -> Result<Format, RouteError> {
    let extension = Path::new(name).extension().and_then(|e| e.to_str());
    match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("gpx") => Ok(Format::Gpx),
        Some("kml") => Ok(Format::Kml),
        Some("geojson" | "json") => Ok(Format::GeoJson),
        Some("kmz") => Err(RouteError::Invalid(format!("{name}: {ZIPPED}"))),
        _ => Err(RouteError::Invalid(format!(
            "{name}: a trace is read from a .gpx, .kml, .geojson or .json file"
        ))),
    }
}

/// The bytes after the mark that a text in UTF-8 may start with, and how
/// many it has.
pub(super) fn without_bom(bytes: &[u8]) -> (&[u8], usize) {
    let start = if bytes.starts_with(b"\xef\xbb\xbf") {
        3
    } else {
        0
    };
    (&bytes[start..], start)
}

/// The bytes as text; an error where they are not UTF-8.
pub(super) fn utf8(bytes: &[u8]) -> Result<&str, Bad> {
    std::str::from_utf8(bytes).or_else(|e| bad(e.valid_up_to(), "the text is not UTF-8"))
}

/// The text of an XML document; an error where it says it is in another
/// encoding and has more than ASCII, and where it has a NUL, which no XML
/// has and the strings of R cannot have.
fn xml(bytes: &[u8]) -> Result<&str, Bad> {
    let declared = declared_encoding(bytes);
    let other = declared.filter(|e| {
        let e = e.to_ascii_lowercase();
        !["utf-8", "utf8", "us-ascii", "ascii"].contains(&e.as_str())
    });
    if let (Some(other), Some(at)) = (other, bytes.iter().position(|b| !b.is_ascii())) {
        return bad(
            at,
            format!(
                "the file says it is in {}; only UTF-8 is supported",
                shown(other)
            ),
        );
    }
    let text = utf8(bytes)?;
    match text.find('\0') {
        Some(at) => bad(at, "a NUL character"),
        None => Ok(text),
    }
}

/// The `encoding` of the XML declaration.
fn declared_encoding(bytes: &[u8]) -> Option<&str> {
    let end = bytes.windows(2).position(|w| w == b"?>")?;
    let declaration = std::str::from_utf8(&bytes[..end]).ok()?;
    let rest = declaration.strip_prefix("<?xml")?;
    let value = rest.split_once("encoding")?.1.trim_start();
    let value = value.strip_prefix('=')?.trim_start();
    let quote = value.chars().next().filter(|c| "\"'".contains(*c))?;
    value[1..].split_once(quote).map(|v| v.0)
}

/// The lines, `(lat, lon)`, of one track, route, placemark or feature, and
/// its name.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Group {
    pub(crate) name: Option<String>,
    pub(crate) lines: Vec<Vec<(f64, f64)>>,
}

/// The most bytes that the second and later lines of the same names may take
/// with these in their ids. A file holds each name once, so without an end to
/// it one of 1 MB could ask for gigabytes. A million lines of a name of 60
/// letters are below it.
const MOST_COPIED: usize = 64 << 20;

/// The traces of the groups, with their ids (see [`read_traces`]), or why
/// they cannot have them.
pub(crate) fn with_ids(groups: Vec<Group>) -> Result<Vec<Trace>, String> {
    let names: Vec<Option<&str>> = groups
        .iter()
        .map(|g| g.name.as_deref().map(str::trim).filter(|n| !n.is_empty()))
        .collect();
    let mut times: HashMap<&str, usize> = HashMap::new();
    for name in names.iter().flatten() {
        *times.entry(name).or_default() += 1;
    }
    // of each group its name, if it is the id, and how many traces it has
    let lines = |g: &Group| g.lines.iter().filter(|l| !l.is_empty()).count();
    let parts: Vec<(Option<&str>, usize)> = names
        .iter()
        .zip(&groups)
        .map(|(name, g)| (name.filter(|n| times[n] == 1), lines(g)))
        .collect();
    let copied = |&(name, n): &(Option<&str>, usize)| {
        let length = name.map_or(0, str::len);
        length.saturating_mul(n.saturating_sub(1))
    };
    let all = parts.iter().map(copied).fold(0, usize::saturating_add);
    if all > MOST_COPIED {
        let most = parts.iter().max_by_key(|p| copied(p));
        let (name, n) = most.map_or(("", 0), |p| (p.0.unwrap_or(""), p.1));
        return Err(format!(
            "the ids of its traces would take {} MB, and at most {} are made: '{}' is too long a \
             name for {n} lines",
            all >> 20,
            MOST_COPIED >> 20,
            shown(name)
        ));
    }
    let made = |by_name: bool| {
        let mut ids: Vec<String> = Vec::with_capacity(parts.iter().map(|p| p.1).sum());
        for (i, &(name, n)) in parts.iter().enumerate() {
            let first = name.filter(|_| by_name);
            let first = first.map_or_else(|| (i + 1).to_string(), str::to_string);
            let at = ids.len();
            if n > 0 {
                ids.push(first);
            }
            for k in 2..=n {
                let id = format!("{}/{k}", ids[at]);
                ids.push(id);
            }
        }
        ids
    };
    let mut ids = made(true);
    let mut seen = HashSet::with_capacity(ids.len());
    if !ids.iter().all(|id| seen.insert(id.as_str())) {
        ids = made(false);
    }
    let lines = groups.into_iter().flat_map(|g| g.lines);
    Ok(ids
        .into_iter()
        .zip(lines.filter(|l| !l.is_empty()))
        .map(|(id, points)| Trace { id, points })
        .collect())
}

/// A place in degrees from the two numbers of a file.
fn degrees(lat: &str, lon: &str, at: usize) -> Result<(f64, f64), Bad> {
    let number = |text: &str, what: &str, most: f64| {
        let value = text.trim().parse::<f64>().ok();
        match value.filter(|v| v.abs() <= most) {
            Some(v) => Ok(v),
            None => bad(at, format!("'{}' is not a {what} in degrees", shown(text))),
        }
    };
    Ok((
        number(lat, "latitude", 90.0)?,
        number(lon, "longitude", 180.0)?,
    ))
}

/// An error unless the first element of the document is `root`.
fn check_root(open: &[&str], root: &str, at: usize) -> Result<(), Bad> {
    match open {
        [name] if *name != root => bad(
            at,
            format!("the document is <{}>, not <{root}>", shown(name)),
        ),
        _ => Ok(()),
    }
}

fn gpx(text: &str) -> Result<Vec<Group>, Bad> {
    let mut reader = Reader::new(text);
    let mut open: Vec<&str> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    while let Some(piece) = reader.piece()? {
        match piece {
            Piece::Start { name, attributes } => {
                open.push(name);
                check_root(&open, "gpx", reader.at)?;
                let group = groups.last_mut();
                match (&open[1..], group) {
                    (["trk"], _) => groups.push(Group::default()),
                    (["rte"], _) => groups.push(Group {
                        name: None,
                        lines: vec![Vec::new()],
                    }),
                    (["trk", "trkseg"], Some(g)) => g.lines.push(Vec::new()),
                    (["trk", "trkseg", "trkpt"] | ["rte", "rtept"], Some(g)) => {
                        let value = |key: &str| {
                            let found = attributes.iter().find(|a| a.0 == key);
                            found.map(|a| &*a.1).ok_or_else(|| Bad {
                                at: reader.at,
                                why: format!("<{name}> has no {key}"),
                            })
                        };
                        let point = degrees(value("lat")?, value("lon")?, reader.at)?;
                        let Some(line) = g.lines.last_mut() else {
                            return bad(reader.at, format!("<{name}> outside of a line"));
                        };
                        line.push(point);
                    }
                    _ => {}
                }
            }
            Piece::End => {
                open.pop();
            }
            Piece::Text(text) => {
                let named = matches!(open[..], ["gpx", "trk" | "rte", "name"]);
                if let (true, Some(g)) = (named, groups.last_mut()) {
                    g.name.get_or_insert_with(String::new).push_str(&text);
                }
            }
        }
    }
    Ok(groups)
}

/// What a KML element says, and the byte each run of its text starts at.
#[derive(Default)]
struct Said {
    runs: Vec<(String, usize)>,
    /// The elements open inside of it.
    deeper: usize,
}

fn kml(text: &str) -> Result<Vec<Group>, Bad> {
    let mut reader = Reader::new(text);
    let mut open: Vec<&str> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    // the placemark, the track and the element with a text to read at hand:
    // none of them has another of its kind inside
    let mut placemark: Option<Group> = None;
    let mut track: Option<Vec<(f64, f64)>> = None;
    let mut said: Option<Said> = None;
    // a line of no placemark is one of its own
    let add = |placemark: &mut Option<Group>, groups: &mut Vec<Group>, line: Vec<_>| {
        if let Some(p) = placemark {
            p.lines.push(line);
        } else {
            groups.push(Group {
                name: None,
                lines: vec![line],
            });
        }
    };
    let has_lines = |g: &Group| g.lines.iter().any(|l| !l.is_empty());
    while let Some(piece) = reader.piece()? {
        match piece {
            Piece::Start { name, .. } => {
                let within = open.last().copied();
                open.push(name);
                check_root(&open, "kml", reader.at)?;
                if let Some(said) = &mut said {
                    if let Some(within @ ("coordinates" | "coord")) = within {
                        return bad(reader.at, format!("<{}> inside a <{within}>", shown(name)));
                    }
                    said.deeper += 1;
                }
                match (within, name) {
                    (_, "Placemark" | "Track") if track.is_some() => {
                        return bad(reader.at, format!("<{name}> inside a <gx:Track>"));
                    }
                    (_, "Placemark") if placemark.is_some() => {
                        return bad(reader.at, "<Placemark> inside a <Placemark>");
                    }
                    (_, "Placemark") => placemark = Some(Group::default()),
                    (_, "Track") => track = Some(Vec::new()),
                    (Some("Placemark"), "name")
                    | (Some("LineString"), "coordinates")
                    | (Some("Track"), "coord")
                        if said.is_none() =>
                    {
                        said = Some(Said::default());
                    }
                    _ => {}
                }
            }
            Piece::Text(text) => {
                if let Some(said) = said.as_mut().filter(|s| s.deeper == 0) {
                    said.runs.push((text.into_owned(), reader.at));
                }
            }
            Piece::End => {
                let name = open.pop();
                if let Some(said) = said.as_mut().filter(|s| s.deeper > 0) {
                    said.deeper -= 1;
                } else if let Some(Said { runs, .. }) = said.take() {
                    match name {
                        Some("name") => {
                            if let Some(p) = &mut placemark {
                                p.name = Some(runs.into_iter().map(|r| r.0).collect());
                            }
                        }
                        Some("coordinates") => {
                            add(&mut placemark, &mut groups, coordinates(&runs)?);
                        }
                        _ => {
                            let at = runs.first().map_or(reader.at, |r| r.1);
                            let Some(track) = &mut track else {
                                return bad(at, "<gx:coord> outside of a <gx:Track>");
                            };
                            track.push(coord(runs, at)?);
                        }
                    }
                }
                match name {
                    Some("Track") => {
                        let line = track.take().unwrap_or_default();
                        add(&mut placemark, &mut groups, line);
                    }
                    Some("Placemark") => groups.extend(placemark.take().filter(has_lines)),
                    _ => {}
                }
            }
        }
    }
    groups.retain(has_lines);
    Ok(groups)
}

/// The point of a `gx:coord`: longitude, latitude and maybe a height, with
/// blanks between them.
fn coord(runs: Vec<(String, usize)>, at: usize) -> Result<(f64, f64), Bad> {
    let text: String = runs.into_iter().map(|r| r.0).collect();
    let mut parts = text.split_ascii_whitespace();
    match (parts.next(), parts.next()) {
        (Some(lon), Some(lat)) => degrees(lat, lon, at),
        _ => bad(at, "a <gx:coord> without a longitude and a latitude"),
    }
}

/// The points of a KML `coordinates`: `lon,lat` or `lon,lat,height`, with
/// blanks between them.
fn coordinates(said: &[(String, usize)]) -> Result<Vec<(f64, f64)>, Bad> {
    let mut text = String::new();
    let mut runs = Vec::new();
    for (run, at) in said {
        runs.push((text.len(), *at));
        text.push_str(run);
    }
    // the byte of the file, right but for entities, which numbers have not
    let byte = |i: usize| {
        let (start, at) = runs[runs.partition_point(|r| r.0 <= i).saturating_sub(1)];
        at + i - start
    };
    let mut out = Vec::new();
    for tuple in text.split_ascii_whitespace() {
        let at = byte(tuple.as_ptr() as usize - text.as_ptr() as usize);
        let mut parts = tuple.split(',');
        let (lon, lat, height) = (parts.next(), parts.next(), parts.next());
        let (Some(lon), Some(lat), None) = (lon, lat, parts.next()) else {
            return bad(
                at,
                format!("'{}' is not longitude,latitude,height", shown(tuple)),
            );
        };
        if height.is_some_and(|h| h.parse::<f64>().is_err()) {
            return bad(
                at,
                format!("the height of '{}' is not a number", shown(tuple)),
            );
        }
        out.push(degrees(lat, lon, at)?);
    }
    Ok(out)
}

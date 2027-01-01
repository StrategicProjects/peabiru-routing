//! The lines of GeoJSON files, for [`read_traces`](crate::read_traces).

use super::files::Group;
use super::json::{Kind, Reader};
use super::xml::{bad, shown, Bad};
use crate::elevation::crs::{lookup, Crs, SUPPORTED};

/// The lines of the features of a document, and how many geometries of
/// other types there are.
pub(super) fn geojson(text: &str) -> Result<(Vec<Group>, usize), Bad> {
    let document = Document {
        text,
        crs: crs_of(text)?,
    };
    let mut reader = Reader::new(text, 0);
    let (kind, at) = reader.peek()?;
    let mut out = Features::default();
    if kind == Kind::Object {
        let mut whole = document.members(&mut reader, true)?;
        // a geometry or a feature that has such a member too is itself
        let collection = matches!(whole.kind.as_deref(), None | Some("FeatureCollection"));
        match whole.features.take().filter(|_| collection) {
            Some(features) => out = features,
            None => out.add(document.of_feature(whole, at)),
        }
    } else {
        out.add(document.feature(&mut reader)?);
    }
    match out.wrong {
        Some(wrong) => Err(wrong),
        None => Ok((out.groups, out.others)),
    }
}

/// The system of the coordinates of a document, which has to be known before
/// them and may be written after: that of its `crs`, and WGS 84 without one.
/// It reads all of the text, so what is no JSON is told first.
fn crs_of(text: &str) -> Result<Crs, Bad> {
    let mut reader = Reader::new(text, 0);
    let mut found = Ok(None);
    if reader.peek()?.0 == Kind::Object {
        reader.object(|r, name, _| {
            if name == "crs" {
                found = crs(r)?;
                return Ok(());
            }
            r.skip()
        })?;
    } else {
        reader.skip()?;
    }
    reader.end()?;
    Ok(found?.unwrap_or_else(|| lookup(4326).expect("a system that is known")))
}

/// A text and the system of its coordinates.
struct Document<'a> {
    text: &'a str,
    crs: Crs,
}

type Lines = Vec<Vec<(f64, f64)>>;

/// What a geometry has. What is wrong with it is told only when it is used:
/// a member that says nothing for the type of its object may be anything.
#[derive(Default)]
struct Found {
    lines: Lines,
    /// How many of its parts are no lines.
    others: usize,
    wrong: Option<Bad>,
}

impl Found {
    fn wrong(wrong: Bad) -> Found {
        Found {
            wrong: Some(wrong),
            ..Found::default()
        }
    }

    fn no_line() -> Found {
        Found {
            others: 1,
            ..Found::default()
        }
    }

    fn add(&mut self, mut part: Found) {
        if self.lines.is_empty() {
            self.lines = part.lines;
        } else {
            self.lines.append(&mut part.lines);
        }
        self.others += part.others;
        self.wrong = self.wrong.take().or(part.wrong);
    }
}

#[derive(Default)]
struct Features {
    groups: Vec<Group>,
    others: usize,
    wrong: Option<Bad>,
}

impl Features {
    fn add(&mut self, (name, found): (Option<String>, Found)) {
        self.others += found.others;
        self.wrong = self.wrong.take().or(found.wrong);
        // one with lines of no points counts for the numbers of the next
        if !found.lines.is_empty() {
            self.groups.push(Group {
                name,
                lines: found.lines,
            });
        }
    }
}

/// The members of an object that say something of its lines.
#[derive(Default)]
struct Members {
    kind: Option<String>,
    /// The byte the coordinates start at: what they are depends on the
    /// type, which may come after them.
    coordinates: Option<usize>,
    geometry: Option<Found>,
    geometries: Found,
    /// What is wrong with the `crs`, if there is one.
    crs: Option<Bad>,
    id: Option<String>,
    /// The `trace_id`, the `id` and the `name` of the properties.
    properties: [Option<String>; 3],
    features: Option<Features>,
}

/// An error if one of the `names` that are read comes a second time in an
/// object, whose `seen` has a bit for each.
fn once(names: &[&str], seen: &mut u32, name: &str, at: usize) -> Result<(), Bad> {
    if let Some(i) = names.iter().position(|n| *n == name) {
        if *seen & 1 << i != 0 {
            return bad(at, format!("\"{name}\" is there twice in an object"));
        }
        *seen |= 1 << i;
    }
    Ok(())
}

const READ: [&str; 8] = [
    "type",
    "coordinates",
    "geometry",
    "geometries",
    "crs",
    "id",
    "properties",
    "features",
];

impl Document<'_> {
    /// Read an object, which is the next value; its `features` only if it is
    /// the document (`top`).
    fn members(&self, reader: &mut Reader, top: bool) -> Result<Members, Bad> {
        let mut out = Members::default();
        let mut seen = 0;
        reader.object(|r, name, at| {
            once(&READ, &mut seen, name, at)?;
            let (kind, start) = r.peek()?;
            match (name, kind) {
                ("type", Kind::String) => out.kind = Some(r.string()?.into_owned()),
                // no type, which is not the same as being without one
                ("type", _) => {
                    out.kind = Some(String::new());
                    r.skip()?;
                }
                ("coordinates", _) => {
                    out.coordinates = Some(start);
                    r.skip()?;
                }
                ("geometry", _) => out.geometry = Some(self.geometry(r)?),
                ("geometries", Kind::Array) => r.array(|r| {
                    out.geometries.add(self.geometry(r)?);
                    Ok(())
                })?,
                // the document's own, or one inside that has to be the same
                ("crs", _) => out.crs = self.other_crs(crs(r)?, start),
                ("id", _) => out.id = id(r)?,
                ("properties", Kind::Object) => {
                    let names = ["trace_id", "id", "name"];
                    let mut seen = 0;
                    r.object(|r, name, at| {
                        once(&names, &mut seen, name, at)?;
                        match names.iter().position(|n| *n == name) {
                            Some(i) => out.properties[i] = id(r)?,
                            None => r.skip()?,
                        }
                        Ok(())
                    })?;
                }
                ("features", Kind::Array) if top => {
                    let mut features = Features::default();
                    r.array(|r| {
                        features.add(self.feature(r)?);
                        Ok(())
                    })?;
                    out.features = Some(features);
                }
                _ => r.skip()?,
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// What is wrong with a `crs` at a byte: that of the document is for all
    /// of it.
    fn other_crs(&self, crs: Result<Option<Crs>, Bad>, at: usize) -> Option<Bad> {
        match crs {
            Ok(Some(crs)) if crs.code != self.crs.code => {
                let why = format!(
                    "a crs inside the document, {}, is not that of the document, {}",
                    crs.label(),
                    self.crs.label()
                );
                Some(Bad { at, why })
            }
            Ok(_) => None,
            Err(wrong) => Some(wrong),
        }
    }

    /// Read the next value as a feature, or as a geometry alone.
    fn feature(&self, reader: &mut Reader) -> Result<(Option<String>, Found), Bad> {
        let (kind, at) = reader.peek()?;
        if kind == Kind::Object {
            return Ok(self.of_feature(self.members(reader, false)?, at));
        }
        Ok((None, self.geometry(reader)?))
    }

    /// Read the next value as a geometry; `null` is one of no lines.
    fn geometry(&self, reader: &mut Reader) -> Result<Found, Bad> {
        let (kind, at) = reader.peek()?;
        if kind == Kind::Object {
            return Ok(self.of_geometry(self.members(reader, false)?, at));
        }
        reader.skip()?;
        Ok(match kind {
            Kind::Null => Found::no_line(),
            _ => Found::wrong(unknown(at, None)),
        })
    }

    /// The id and the lines of a feature, or of a geometry alone, that
    /// starts at the byte `at`.
    fn of_feature(&self, mut m: Members, at: usize) -> (Option<String>, Found) {
        let [trace_id, own, name] = std::mem::take(&mut m.properties);
        let id = trace_id.or(own).or(m.id.take()).or(name);
        let mut found = if m.kind.as_deref() == Some("Feature") {
            let mut found = m.geometry.unwrap_or_else(Found::no_line);
            found.wrong = m.crs.or(found.wrong);
            found
        } else {
            self.of_geometry(m, at)
        };
        // JSON may have one, and R has no such strings
        if !found.lines.is_empty() && id.as_ref().is_some_and(|id| id.contains('\0')) {
            let why = "the id of the lines has a NUL character (\\u0000)".into();
            found.wrong = found.wrong.or(Some(Bad { at, why }));
        }
        (id, found)
    }

    /// The lines of a geometry that starts at the byte `at`.
    fn of_geometry(&self, m: Members, at: usize) -> Found {
        if let Some(wrong) = m.crs {
            return Found::wrong(wrong);
        }
        let lines = match m.kind.as_deref() {
            Some("LineString") => self.line(m.coordinates, at).map(|l| vec![l]),
            Some("MultiLineString") => self.lines(m.coordinates, at),
            Some("GeometryCollection") => return m.geometries,
            Some("Point" | "MultiPoint" | "Polygon" | "MultiPolygon") => return Found::no_line(),
            kind => Err(unknown(at, kind)),
        };
        match lines {
            Ok(lines) => Found {
                lines,
                ..Found::default()
            },
            Err(wrong) => Found::wrong(wrong),
        }
    }

    /// The lines whose coordinates start at a byte, those of the geometry at
    /// the byte `at`.
    fn lines(&self, start: Option<usize>, at: usize) -> Result<Lines, Bad> {
        let Some(start) = start else {
            return no_coordinates(at);
        };
        let mut reader = Reader::new(self.text, start);
        expect(&mut reader, Kind::Array)?;
        let mut out = Vec::new();
        reader.array(|r| {
            out.push(self.points(r)?);
            Ok(())
        })?;
        Ok(out)
    }

    /// [`Document::lines`] of a geometry of a single one.
    fn line(&self, start: Option<usize>, at: usize) -> Result<Vec<(f64, f64)>, Bad> {
        match start {
            Some(start) => self.points(&mut Reader::new(self.text, start)),
            None => no_coordinates(at),
        }
    }

    /// Read the points of a line: longitude and latitude, or easting and
    /// northing, and what comes after them (a height), which is left.
    fn points(&self, reader: &mut Reader) -> Result<Vec<(f64, f64)>, Bad> {
        let mut out = Vec::new();
        expect(reader, Kind::Array)?;
        reader.array(|r| {
            let at = expect(r, Kind::Array)?;
            let mut place = [""; 2];
            let mut n = 0;
            r.array(|r| {
                if n < 2 {
                    expect(r, Kind::Number)?;
                    place[n] = r.number()?;
                    n += 1;
                    return Ok(());
                }
                r.skip()
            })?;
            if n < 2 {
                return no_coordinates(at);
            }
            let xy = place.map(|text| text.parse::<f64>().unwrap_or(f64::NAN));
            let Some((lon, lat)) = self.crs.invert(xy[0], xy[1]) else {
                let what = match self.crs.code {
                    4326 => "degrees (longitude, latitude)".to_string(),
                    _ => self.crs.label(),
                };
                let [x, y] = place.map(shown);
                return bad(at, format!("[{x},{y}] is not a place in {what}"));
            };
            out.push((lat, lon));
            Ok(())
        })?;
        Ok(out)
    }
}

fn unknown(at: usize, kind: Option<&str>) -> Bad {
    let kind = kind.filter(|k| !k.is_empty());
    let kind = kind.map_or(String::new(), |k| format!(", '{}'", shown(k)));
    Bad {
        at,
        why: format!("not GeoJSON: a geometry of no known type{kind}"),
    }
}

/// An error unless the next value is of this kind; the byte it is at.
fn expect(reader: &mut Reader, kind: Kind) -> Result<usize, Bad> {
    match reader.peek()? {
        (k, at) if k == kind => Ok(at),
        (_, at) => no_coordinates(at),
    }
}

fn no_coordinates<T>(at: usize) -> Result<T, Bad> {
    bad(at, "bad coordinates in a geometry")
}

/// Read a value as an id: a text that is not blank or a number, a whole one
/// without decimals. Anything else is no id.
fn id(reader: &mut Reader) -> Result<Option<String>, Bad> {
    match reader.peek()?.0 {
        Kind::String => {
            let text = reader.string()?;
            Ok(Some(text.into_owned()).filter(|t| !t.trim().is_empty()))
        }
        Kind::Number => reader.number().map(number_text).map(Some),
        _ => reader.skip().map(|()| None),
    }
}

/// A number as an id: as it is written if it is an integer of 64 bits, and
/// else the shortest that gives the same number.
fn number_text(token: &str) -> String {
    if token.parse::<i64>().is_ok() || token.parse::<u64>().is_ok() {
        return token.to_string();
    }
    let x = token.parse::<f64>().unwrap_or(f64::NAN);
    if !x.is_finite() {
        token.to_string()
    } else if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
        format!("{x:.0}")
    } else if (1e-5..1e-4).contains(&x.abs()) {
        x.to_string()
    } else {
        // with an exponent, and its sign, where the number is very large or
        // small
        let text = format!("{x:?}");
        match text.split_once('e') {
            Some((digits, power)) if !power.starts_with('-') => format!("{digits}e+{power}"),
            _ => text,
        }
    }
}

/// Read a `crs`: the system, or why the coordinates cannot be read in it.
/// One that is a link is never followed, and `null` stands for none.
fn crs(reader: &mut Reader) -> Result<Result<Option<Crs>, Bad>, Bad> {
    let (value, start) = reader.peek()?;
    let refused = |what: &str| {
        let why = format!("the crs {what}: give the lines in one of {SUPPORTED}");
        Ok(Err(Bad { at: start, why }))
    };
    match value {
        Kind::Object => {}
        Kind::Null => return reader.skip().map(|()| Ok(None)),
        _ => {
            reader.skip()?;
            return refused("is not an object with a name");
        }
    }
    let mut kind = None;
    let mut name = None;
    let mut seen = 0;
    reader.object(|r, member, at| {
        once(&["type", "properties"], &mut seen, member, at)?;
        match (member, r.peek()?.0) {
            ("type", Kind::String) => kind = Some(r.string()?),
            ("properties", Kind::Object) => {
                let mut seen = 0;
                r.object(|r, member, at| {
                    once(&["name"], &mut seen, member, at)?;
                    match (member, r.peek()?.0) {
                        ("name", Kind::String) => name = Some(r.string()?),
                        _ => r.skip()?,
                    }
                    Ok(())
                })?;
            }
            _ => r.skip()?,
        }
        Ok(())
    })?;
    match (kind.as_deref(), name) {
        (Some("name"), Some(name)) => match named(&name) {
            Some(crs) => Ok(Ok(Some(crs))),
            None => refused(&format!("is '{}', which is not supported", shown(&name))),
        },
        (Some("link"), _) => refused("is a link, which is not followed"),
        _ => refused("has no name"),
    }
}

/// The system of a name: `EPSG:` and a code or `CRS84`, short, as a URN or as
/// an address of opengis.net.
fn named(name: &str) -> Option<Crs> {
    let name = name.trim().to_ascii_lowercase();
    let long = [
        ("urn:ogc:def:crs:", ':'),
        ("urn:x-ogc:def:crs:", ':'),
        ("http://www.opengis.net/def/crs/", '/'),
        ("https://www.opengis.net/def/crs/", '/'),
    ];
    let found = long
        .iter()
        .find_map(|(start, apart)| Some((name.strip_prefix(start)?, *apart)));
    let parts: Vec<&str> = match found {
        // an authority, a version and a code
        Some((rest, apart)) => match rest.split(apart).collect::<Vec<_>>()[..] {
            [authority, _, code] => vec![authority, code],
            _ => return None,
        },
        None => name.split(':').collect(),
    };
    let code = match parts[..] {
        ["crs84"] | ["crs", "84"] | ["ogc", "crs84" | "crs84h"] => 4326,
        ["epsg", code] if code.bytes().all(|b| b.is_ascii_digit()) => code.parse().ok()?,
        _ => return None,
    };
    lookup(match code {
        // with a height, which is not read
        4979 => 4326,
        4989 => 4674,
        code => code,
    })
}

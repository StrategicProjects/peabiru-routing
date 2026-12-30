//! The lines of GeoJSON files, for [`read_traces`](crate::read_traces).

use super::files::Group;
use super::json::{Kind, Reader};
use super::xml::{bad, shown, Bad};

/// The lines of the features of a document, and how many geometries of
/// other types there are.
pub(super) fn geojson(text: &str) -> Result<(Vec<Group>, usize), Bad> {
    let mut reader = Reader::new(text, 0);
    let (kind, at) = reader.peek()?;
    let mut out = Features::default();
    if kind == Kind::Object {
        let mut whole = members(&mut reader, text, true)?;
        reader.end()?;
        // before what is wrong with the lines, which may come of it
        if let Some(wrong) = whole.crs.take() {
            return Err(wrong);
        }
        match whole.features.take() {
            Some(features) => out = features,
            None => out.add(whole.feature(text, at)),
        }
    } else {
        let whole = feature(&mut reader, text)?;
        reader.end()?;
        out.add(whole);
    }
    match out.wrong {
        Some(wrong) => Err(wrong),
        None => Ok((out.groups, out.others)),
    }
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
    /// What is wrong with the `crs`.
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

/// Read an object, which is the next value; its `features` only if it is
/// the document (`top`).
fn members(reader: &mut Reader, text: &str, top: bool) -> Result<Members, Bad> {
    let mut out = Members::default();
    let mut seen = 0;
    reader.object(|r, name, at| {
        once(&READ, &mut seen, name, at)?;
        let (kind, start) = r.peek()?;
        match (name, kind) {
            ("type", Kind::String) => out.kind = Some(r.string()?.into_owned()),
            ("coordinates", _) => {
                out.coordinates = Some(start);
                r.skip()?;
            }
            ("geometry", _) => out.geometry = Some(geometry(r, text)?),
            ("geometries", Kind::Array) => r.array(|r| {
                out.geometries.add(geometry(r, text)?);
                Ok(())
            })?,
            ("crs", Kind::Object) => out.crs = crs(r, start)?,
            ("crs", Kind::Null) => r.skip()?,
            ("crs", _) => {
                out.crs = Some(refused(start, "is not one"));
                r.skip()?;
            }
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
                    features.add(feature(r, text)?);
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

/// Read the next value as a feature, or as a geometry alone.
fn feature(reader: &mut Reader, text: &str) -> Result<(Option<String>, Found), Bad> {
    let (kind, at) = reader.peek()?;
    if kind == Kind::Object {
        return Ok(members(reader, text, false)?.feature(text, at));
    }
    Ok((None, geometry(reader, text)?))
}

/// Read the next value as a geometry; `null` is one of no lines.
fn geometry(reader: &mut Reader, text: &str) -> Result<Found, Bad> {
    let (kind, at) = reader.peek()?;
    if kind == Kind::Object {
        return Ok(members(reader, text, false)?.geometry(text, at));
    }
    reader.skip()?;
    Ok(match kind {
        Kind::Null => Found::no_line(),
        _ => Found::wrong(unknown(at, None)),
    })
}

fn unknown(at: usize, kind: Option<&str>) -> Bad {
    let kind = kind.map_or(String::new(), |k| format!(", '{}'", shown(k)));
    Bad {
        at,
        why: format!("not GeoJSON: a geometry of no known type{kind}"),
    }
}

impl Members {
    /// The id and the lines of a feature, or of a geometry alone, that
    /// starts at the byte `at`.
    fn feature(mut self, text: &str, at: usize) -> (Option<String>, Found) {
        let [trace_id, own, name] = std::mem::take(&mut self.properties);
        let id = trace_id.or(own).or(self.id.take()).or(name);
        if self.kind.as_deref() != Some("Feature") {
            return (id, self.geometry(text, at));
        }
        let mut found = self.geometry.unwrap_or_else(Found::no_line);
        found.wrong = self.crs.or(found.wrong);
        (id, found)
    }

    /// The lines of a geometry that starts at the byte `at`.
    fn geometry(self, text: &str, at: usize) -> Found {
        if let Some(wrong) = self.crs {
            return Found::wrong(wrong);
        }
        let lines = match self.kind.as_deref() {
            Some("LineString") => line(text, self.coordinates, at).map(|l| vec![l]),
            Some("MultiLineString") => lines(text, self.coordinates, at),
            Some("GeometryCollection") => return self.geometries,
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

/// The lines whose coordinates start at a byte, those of the geometry at
/// the byte `at`.
fn lines(text: &str, start: Option<usize>, at: usize) -> Result<Lines, Bad> {
    let Some(start) = start else {
        return no_coordinates(at);
    };
    let mut reader = Reader::new(text, start);
    expect(&mut reader, Kind::Array)?;
    let mut out = Vec::new();
    reader.array(|r| {
        out.push(points(r)?);
        Ok(())
    })?;
    Ok(out)
}

/// [`lines`] of a geometry of a single one.
fn line(text: &str, start: Option<usize>, at: usize) -> Result<Vec<(f64, f64)>, Bad> {
    match start {
        Some(start) => points(&mut Reader::new(text, start)),
        None => no_coordinates(at),
    }
}

/// Read the points of a line: longitude, latitude and what comes after them
/// (a height), which is left.
fn points(reader: &mut Reader) -> Result<Vec<(f64, f64)>, Bad> {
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
        let [lon, lat] = place;
        let degrees = |text: &str, most: f64| {
            let value = text.parse::<f64>().ok();
            value.filter(|v| v.abs() <= most)
        };
        let (Some(x), Some(y)) = (degrees(lon, 180.0), degrees(lat, 90.0)) else {
            let place = format!("[{},{}]", shown(lon), shown(lat));
            return bad(
                at,
                format!("{place} is not a place in degrees (longitude, latitude)"),
            );
        };
        out.push((y, x));
        Ok(())
    })?;
    Ok(out)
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
    } else if x.fract() == 0.0 && x.abs() < 1e15 {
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

fn refused(at: usize, why: &str) -> Bad {
    Bad {
        at,
        why: format!(
            "the crs {why}: only longitude and latitude in WGS 84 (EPSG:4326) are read; give the \
             lines in it"
        ),
    }
}

/// Read a `crs`, an object that starts at the byte `at`, and say what is
/// wrong with it, if anything. One that is a link is never followed.
fn crs(reader: &mut Reader, at: usize) -> Result<Option<Bad>, Bad> {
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
    Ok(match (kind.as_deref(), name) {
        (Some("name"), Some(name)) if is_wgs84(&name) => None,
        (Some("name"), Some(name)) => Some(refused(at, &format!("is '{}'", shown(&name)))),
        (Some("link"), _) => Some(refused(at, "is a link, which is not followed")),
        _ => Some(refused(at, "has no name")),
    })
}

/// Whether a name is one of those of WGS 84 in degrees.
fn is_wgs84(name: &str) -> bool {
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
            _ => return false,
        },
        None => name.split(':').collect(),
    };
    matches!(
        parts[..],
        ["crs84"] | ["crs", "84"] | ["ogc", "crs84" | "crs84h"] | ["epsg", "4326"]
    )
}

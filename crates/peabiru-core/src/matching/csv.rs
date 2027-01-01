//! The points of the traces of CSV files, for the command line and the
//! packages.

use super::files::{utf8, without_bom};
use super::xml::Bad;
use super::Trace;
use crate::RouteError;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// The traces of a CSV file called `name`: the points are its rows, in order,
/// with columns `lon` and `lat` (degrees) and, for more than one trace,
/// `trace_id`, whose text is the id. The traces come in the order they first
/// appear; without `trace_id` all are one, `1`. Other columns are not read.
///
/// The fields have commas between them, and quotes around those that have a
/// comma, a quote (written twice) or the end of a line. Every row has as
/// many fields as the header. The only others read are those that R writes
/// with the names of the rows, which have no name in the header: one field
/// more than it in every row, the first, which is in quotes and different in
/// each. So a comma is never taken for a decimal sign, nor for the end of a
/// number that has one.
pub(crate) fn csv(name: &str, bytes: &[u8]) -> Result<Vec<Trace>, RouteError> {
    let invalid = |why: String| RouteError::Invalid(why);
    let (bytes, start) = without_bom(bytes);
    let at_byte = |b: Bad| invalid(format!("{name}: byte {}: {}", b.at + start + 1, b.why));
    let text = utf8(bytes).map_err(at_byte)?;
    if let Some(at) = text.find('\0') {
        let why = "a NUL character".to_string();
        return Err(at_byte(Bad { at, why }));
    }
    let mut records = Records { text, next: 0 };
    let mut fields = Vec::new();
    records.next(&mut fields).map_err(at_byte)?;
    let header: Vec<String> = fields.iter().map(|f| f.text.trim().to_string()).collect();
    let column = |wanted: &str| {
        let mut all = (0..header.len()).filter(|&k| header[k] == wanted);
        match (all.next(), all.next()) {
            (_, Some(_)) => Err(invalid(format!("{name}: there are two columns '{wanted}'"))),
            (found, None) => Ok(found),
        }
    };
    let needed = |wanted: &str| {
        column(wanted)?.ok_or_else(|| {
            invalid(format!(
                "{name}: there is no column '{wanted}': the points of traces have 'lon' and \
                 'lat', with a comma between one column and the next"
            ))
        })
    };
    let (lon, lat, id) = (needed("lon")?, needed("lat")?, column("trace_id")?);

    let mut traces: Vec<Trace> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    // the names of the rows, when they have them
    let mut row_names: Option<HashSet<Cow<str>>> = None;
    let mut row = 0;
    while records.next(&mut fields).map_err(at_byte)? {
        row += 1;
        if row == 1 && fields.len() == header.len() + 1 && fields[0].quoted {
            row_names = Some(HashSet::new());
        }
        let expected = header.len() + usize::from(row_names.is_some());
        let named = match &mut row_names {
            Some(names) if fields.len() == expected => {
                fields[0].quoted && names.insert(std::mem::take(&mut fields[0].text))
            }
            _ => true,
        };
        if fields.len() != expected || !named {
            let n = |k: usize| format!("{k} field{}", if k == 1 { "" } else { "s" });
            return Err(invalid(format!(
                "{name}: row {row} has {} and the header {}: a comma is the end of a field, not \
                 a decimal sign",
                n(fields.len()),
                n(header.len())
            )));
        }
        let fields = &fields[expected - header.len()..];
        let degrees = |k: usize, what: &str, most: f64| -> Result<Option<f64>, RouteError> {
            let text = fields[k].text.trim();
            if ["", "NA"].contains(&text) || text.eq_ignore_ascii_case("nan") {
                return Ok(None);
            }
            let wrong = |is: &str| {
                let text = super::xml::shown(text);
                invalid(format!(
                    "{name}: {} \"{text}\" of row {row} is not a {is}",
                    header[k]
                ))
            };
            let value: f64 = text.parse().map_err(|_| wrong("number"))?;
            if value.abs() > most {
                return Err(wrong(&format!("{what} in degrees")));
            }
            Ok(Some(value))
        };
        let place = (
            degrees(lat, "latitude", 90.0)?,
            degrees(lon, "longitude", 180.0)?,
        );
        let (Some(lat), Some(lon)) = place else {
            return Err(invalid(format!(
                "A coordinate is missing in row {row} of '{name}': leave the point out."
            )));
        };
        let id = id.map_or("1", |k| &*fields[k].text);
        if id.trim().is_empty() {
            return Err(invalid(format!(
                "The trace_id is missing in row {row} of '{name}'."
            )));
        }
        let k = match by_id.get(id) {
            Some(&k) => k,
            None => {
                by_id.insert(id.to_string(), traces.len());
                traces.push(Trace::new(id, Vec::new()));
                traces.len() - 1
            }
        };
        traces[k].points.push((lat, lon));
    }
    if traces.is_empty() {
        return Err(invalid(format!("'{name}' has no points.")));
    }
    Ok(traces)
}

struct Field<'a> {
    text: Cow<'a, str>,
    /// It is in quotes, which are not in the text.
    quoted: bool,
}

struct Records<'a> {
    text: &'a str,
    /// The next byte to read.
    next: usize,
}

impl<'a> Records<'a> {
    /// Read the fields of the next line that is not blank; whether there is
    /// one.
    fn next(&mut self, out: &mut Vec<Field<'a>>) -> Result<bool, Bad> {
        out.clear();
        while self.next < self.text.len() {
            loop {
                let field = self.field()?;
                out.push(field);
                let rest = &self.text[self.next..];
                if rest.starts_with(',') {
                    self.next += 1;
                    continue;
                }
                self.next += match rest.as_bytes() {
                    [b'\r', b'\n', ..] => 2,
                    [] => 0,
                    _ => 1,
                };
                break;
            }
            match &out[..] {
                [only] if !only.quoted && only.text.trim().is_empty() => out.clear(),
                _ => return Ok(true),
            }
        }
        Ok(false)
    }

    /// Read a field, up to what ends it: a comma or the end of the line.
    fn field(&mut self) -> Result<Field<'a>, Bad> {
        const ENDS: [char; 3] = [',', '\n', '\r'];
        let text = self.text;
        let rest = &text[self.next..];
        let blank = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if !rest[blank..].starts_with('"') {
            let plain = &rest[..rest.find(ENDS).unwrap_or(rest.len())];
            self.next += plain.len();
            return Ok(Field {
                text: Cow::Borrowed(plain),
                quoted: false,
            });
        }
        let start = self.next + blank;
        let mut from = start + 1;
        let mut out = Cow::Borrowed("");
        loop {
            let Some(n) = text[from..].find('"') else {
                let why = "a quote has no end".to_string();
                return Err(Bad { at: start, why });
            };
            out += &text[from..from + n];
            from += n + 1;
            if !text[from..].starts_with('"') {
                break;
            }
            out += "\"";
            from += 1;
        }
        let rest = text[from..].trim_start_matches([' ', '\t']);
        self.next = text.len() - rest.len();
        if !rest.is_empty() && !rest.starts_with(ENDS) {
            let why = "text after the quote that ends a field".to_string();
            return Err(Bad { at: self.next, why });
        }
        Ok(Field {
            text: out,
            quoted: true,
        })
    }
}

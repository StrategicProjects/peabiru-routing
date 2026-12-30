//! The names, numbers and destinations of the streets, as OpenStreetMap
//! tags them: kept with the network when it is built with
//! [`BuildOptions::street_names`](crate::BuildOptions::street_names), and
//! read by [`street_edge_attributes`](crate::street_edge_attributes) and
//! [`driving_directions`](crate::driving_directions).
//!
//! Each edge pair holds the number of a record, each record the numbers of
//! its texts, and each distinct record and text is kept once: the edges of
//! a way, the parts a split makes of them and the ways tagged alike share
//! them. Nothing here takes part in routing.

use super::flags::ALLOWS_CAR;
use super::labels::tag;
use crate::saved::io::{Read, Sink, Source};
use std::collections::HashMap;
use std::sync::Arc;

/// In place of the number of a record or of a text: there is none.
const NONE: u32 = u32::MAX;

/// The texts of a record, by their place in it.
const NAME: usize = 0;
const REF: usize = 1;
/// The forward edge's, followed by the backward edge's.
const DESTINATION: usize = 2;
/// The forward edge's, followed by the backward edge's.
const DESTINATION_REF: usize = 4;
const JUNCTION_REF: usize = 6;
const HIGHWAY: usize = 7;
const FIELDS: usize = 8;

/// What is kept of the tags of a way: the number of each text, or [`NONE`].
type Record = [u32; FIELDS];

/// The records and their texts, which never change once the ways are read.
#[derive(Debug, Default, PartialEq)]
struct Tables {
    records: Vec<Record>,
    texts: Vec<Box<str>>,
}

/// The street names of a network.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StreetNames {
    /// Per edge pair: its record, or [`NONE`] for a pair made from no way
    /// (the connectors of transit stops and park-and-rides).
    pair_record: Vec<u32>,
    /// Shared by the copies of the network.
    tables: Arc<Tables>,
}

/// What is kept for one directed edge; `None` where the way has no such tag.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct EdgeNames<'a> {
    pub(crate) name: Option<&'a str>,
    pub(crate) way_ref: Option<&'a str>,
    pub(crate) destination: Option<&'a str>,
    pub(crate) destination_ref: Option<&'a str>,
    pub(crate) junction_ref: Option<&'a str>,
    pub(crate) highway: Option<&'a str>,
}

impl StreetNames {
    /// The names of directed edge `e`.
    pub(crate) fn edge(&self, e: usize) -> EdgeNames<'_> {
        let record = self.pair_record[e / 2];
        if record == NONE {
            return EdgeNames::default();
        }
        let r = &self.tables.records[record as usize];
        let text = |field: usize| match r[field] {
            NONE => None,
            t => Some(&*self.tables.texts[t as usize]),
        };
        let direction = e % 2;
        EdgeNames {
            name: text(NAME),
            way_ref: text(REF),
            destination: text(DESTINATION + direction),
            destination_ref: text(DESTINATION_REF + direction),
            junction_ref: text(JUNCTION_REF),
            highway: text(HIGHWAY),
        }
    }

    /// Follow a pair added to the network that is made from no way.
    pub(crate) fn push_unnamed(&mut self) {
        self.pair_record.push(NONE);
    }

    /// Give pair `to` the names of pair `from`, the other part of a split.
    pub(crate) fn copy(&mut self, from: usize, to: usize) {
        self.pair_record[to] = self.pair_record[from];
    }

    /// The section of the names in a saved network: the record of each
    /// pair, the records end to end, the texts.
    pub(crate) fn save(&self, to: &mut Sink) {
        let Tables { records, texts } = &*self.tables;
        to.vec(&self.pair_record);
        to.column(FIELDS * records.len(), records.iter().flatten().copied());
        to.strings(texts.len(), texts.iter().map(|t| &**t));
    }

    /// Read the section of a network of `n_pairs` pairs: an error unless
    /// every number is that of a record or a text that is there, or none.
    pub(crate) fn load(from: &mut Source, n_pairs: usize) -> Read<StreetNames> {
        let pair_record: Vec<u32> = from.vec_of(n_pairs, "street names")?;
        let fields: Vec<u32> = from.vec()?;
        if fields.len() % FIELDS != 0 {
            return Err(format!(
                "street names: {} values in records of {FIELDS}",
                fields.len()
            ));
        }
        let texts = from.strings_any("street names")?;
        from.end()?;
        for (numbers, bound) in [
            (&pair_record, fields.len() / FIELDS),
            (&fields, texts.len()),
        ] {
            if let Some(x) = numbers.iter().find(|&&x| x != NONE && x as usize >= bound) {
                return Err(format!("street names: index {x} of {bound}"));
            }
        }
        let records = fields
            .chunks_exact(FIELDS)
            .map(|r| r.try_into().expect("a whole record"))
            .collect();
        let texts = texts.into_iter().map(String::into_boxed_str).collect();
        Ok(StreetNames {
            pair_record,
            tables: Arc::new(Tables { records, texts }),
        })
    }
}

/// The names being gathered while the ways become edge pairs.
#[derive(Default)]
pub(crate) struct NamesBuilder {
    pair_record: Vec<u32>,
    tables: Tables,
    record_number: HashMap<Record, u32>,
    text_number: HashMap<Box<str>, u32>,
}

impl NamesBuilder {
    /// The number of the record of a way with `tags`, whose forward and
    /// backward edges have the permissions `fwd` and `bwd`.
    pub(crate) fn record(&mut self, tags: &[(String, String)], (fwd, bwd): (u32, u32)) -> u32 {
        // the direction a destination given without one is that of: the
        // only one cars may take
        let only = match (fwd & ALLOWS_CAR != 0, bwd & ALLOWS_CAR != 0) {
            (true, false) => Some(0),
            (false, true) => Some(1),
            _ => None,
        };
        let mut r = [NONE; FIELDS];
        r[NAME] = self.text(tag(tags, "name"));
        r[REF] = self.text(tag(tags, "ref"));
        for (field, key) in [
            (DESTINATION, "destination"),
            (DESTINATION_REF, "destination:ref"),
        ] {
            for (direction, suffix) in ["forward", "backward"].into_iter().enumerate() {
                let own = tag(tags, &format!("{key}:{suffix}"));
                let plain = || tag(tags, key).filter(|_| only == Some(direction));
                r[field + direction] = self.text(own.or_else(plain));
            }
        }
        r[JUNCTION_REF] = self.text(tag(tags, "junction:ref"));
        r[HIGHWAY] = self.text(tag(tags, "highway"));
        let records = &mut self.tables.records;
        *self.record_number.entry(r).or_insert_with(|| {
            records.push(r);
            (records.len() - 1) as u32
        })
    }

    fn text(&mut self, text: Option<&str>) -> u32 {
        let Some(text) = text else {
            return NONE;
        };
        if let Some(&n) = self.text_number.get(text) {
            return n;
        }
        let n = self.tables.texts.len() as u32;
        self.tables.texts.push(text.into());
        self.text_number.insert(text.into(), n);
        n
    }

    /// Follow a pair added to the network from the way of `record`.
    pub(crate) fn push(&mut self, record: u32) {
        self.pair_record.push(record);
    }

    pub(crate) fn finish(self) -> StreetNames {
        StreetNames {
            pair_record: self.pair_record,
            tables: Arc::new(self.tables),
        }
    }
}

#[cfg(test)]
mod tests;

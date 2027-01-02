//! A writer of small `.osm.pbf` files for the tests, which may say what no
//! program that writes them would.

use super::pbf::MemberKind;
use super::protobuf::encode::*;

pub(crate) type Texts = Vec<(String, String)>;

/// The members of a relation, and their roles.
pub(crate) type Members = Vec<(MemberKind, i64, String)>;

/// Tags from literals.
pub(crate) fn texts(of: &[(&str, &str)]) -> Texts {
    of.iter().map(|&(k, v)| (k.into(), v.into())).collect()
}

/// The elements of a block: nodes at latitudes and longitudes in 1e-7
/// degrees, ways and relations.
#[derive(Default, Clone)]
pub(crate) struct Block {
    pub(crate) nodes: Vec<(i64, [i64; 2], Texts)>,
    /// Whether the nodes are written as dense ones.
    pub(crate) dense: bool,
    pub(crate) ways: Vec<(i64, Vec<i64>, Texts)>,
    pub(crate) relations: Vec<(i64, Members, Texts)>,
}

/// The string table of a block.
struct Table(Vec<String>);

impl Table {
    fn number(&mut self, text: &str) -> u64 {
        let found = self.0.iter().position(|t| t == text);
        found.unwrap_or_else(|| {
            self.0.push(text.to_string());
            self.0.len() - 1
        }) as u64
    }

    fn tags(&mut self, to: &mut Vec<u8>, tags: &Texts) {
        if !tags.is_empty() {
            field_bytes(to, 2, &packed(tags.iter().map(|t| self.number(&t.0))));
            field_bytes(to, 3, &packed(tags.iter().map(|t| self.number(&t.1))));
        }
    }
}

impl Block {
    /// The block as it is before it is compressed.
    pub(crate) fn bytes(&self) -> Vec<u8> {
        let mut table = Table(vec![String::new()]);
        let mut groups: [Vec<u8>; 3] = Default::default();
        if self.dense {
            let mut dense = Vec::new();
            let all = |of: fn(&(i64, [i64; 2], Texts)) -> i64| {
                packed_delta(&self.nodes.iter().map(of).collect::<Vec<_>>())
            };
            field_bytes(&mut dense, 1, &all(|n| n.0));
            field_bytes(&mut dense, 8, &all(|n| n.1[0]));
            field_bytes(&mut dense, 9, &all(|n| n.1[1]));
            let mut tags = Vec::new();
            for (k, v) in self.nodes.iter().flat_map(|n| {
                let end = (String::new(), String::new());
                n.2.iter().cloned().chain([end])
            }) {
                tags.push(table.number(&k));
                if !k.is_empty() {
                    tags.push(table.number(&v));
                }
            }
            field_bytes(&mut dense, 10, &packed(tags));
            field_bytes(&mut groups[0], 2, &dense);
        } else {
            for (id, [lat, lon], tags) in &self.nodes {
                let mut node = Vec::new();
                field_varint(&mut node, 1, zz(*id));
                table.tags(&mut node, tags);
                field_varint(&mut node, 8, zz(*lat));
                field_varint(&mut node, 9, zz(*lon));
                field_bytes(&mut groups[0], 1, &node);
            }
        }
        for (id, nodes, tags) in &self.ways {
            let mut way = Vec::new();
            field_varint(&mut way, 1, *id as u64);
            table.tags(&mut way, tags);
            field_bytes(&mut way, 8, &packed_delta(nodes));
            field_bytes(&mut groups[1], 3, &way);
        }
        for (id, members, tags) in &self.relations {
            let mut relation = Vec::new();
            field_varint(&mut relation, 1, *id as u64);
            table.tags(&mut relation, tags);
            let roles = members.iter().map(|m| table.number(&m.2));
            field_bytes(&mut relation, 8, &packed(roles));
            let ids: Vec<i64> = members.iter().map(|m| m.1).collect();
            field_bytes(&mut relation, 9, &packed_delta(&ids));
            let kinds = members.iter().map(|m| match m.0 {
                MemberKind::Node => 0,
                MemberKind::Way => 1,
                MemberKind::Relation => 2,
            });
            field_bytes(&mut relation, 10, &packed(kinds));
            field_bytes(&mut groups[2], 4, &relation);
        }
        let groups: Vec<Vec<u8>> = groups.into_iter().filter(|g| !g.is_empty()).collect();
        block(&table.0, &groups)
    }

    /// The bytes of a file of this block.
    pub(crate) fn file(&self) -> Vec<u8> {
        blob("OSMData", &self.bytes(), true)
    }
}

/// A block of groups written by hand over a table of texts.
pub(crate) fn block<T: AsRef<str>>(texts: &[T], groups: &[Vec<u8>]) -> Vec<u8> {
    let mut table = Vec::new();
    for text in texts {
        field_bytes(&mut table, 1, text.as_ref().as_bytes());
    }
    let mut out = Vec::new();
    field_bytes(&mut out, 1, &table);
    groups.iter().for_each(|g| field_bytes(&mut out, 2, g));
    out
}

/// A blob of a file with its header.
pub(crate) fn blob(kind: &str, payload: &[u8], zlib: bool) -> Vec<u8> {
    let mut b = Vec::new();
    if zlib {
        field_varint(&mut b, 2, payload.len() as u64);
        field_bytes(
            &mut b,
            3,
            &miniz_oxide::deflate::compress_to_vec_zlib(payload, 6),
        );
    } else {
        field_bytes(&mut b, 1, payload);
    }
    let mut header = Vec::new();
    field_bytes(&mut header, 1, kind.as_bytes());
    field_varint(&mut header, 3, b.len() as u64);
    let mut out = (header.len() as u32).to_be_bytes().to_vec();
    out.extend(header);
    out.extend(b);
    out
}

/// The streets of a grid of `n` by `n` nodes, 1e-3 degrees apart from
/// latitude and longitude 0 on: node `1 + r * n + c` is in row `r` and column
/// `c`, row `r` is way `1000 + r` and column `c` way `2000 + c`.
pub(crate) fn grid(n: i64) -> Block {
    let street = || texts(&[("highway", "residential")]);
    let node = |r: i64, c: i64| 1 + r * n + c;
    let all = (0..n).flat_map(|r| (0..n).map(move |c| (r, c)));
    let rows = (0..n).map(|r| (1000 + r, (0..n).map(|c| node(r, c)).collect(), street()));
    let columns = (0..n).map(|c| (2000 + c, (0..n).map(|r| node(r, c)).collect(), street()));
    Block {
        nodes: all
            .map(|(r, c)| (node(r, c), [10_000 * r, 10_000 * c], Vec::new()))
            .collect(),
        ways: rows.chain(columns).collect(),
        ..Block::default()
    }
}

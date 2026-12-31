//! Ways in little memory: their tags and nodes as bytes, much as the file
//! has them, some thousands of ways together.
//!
//! The streets of a country are millions of ways. As vectors of strings
//! they take some 500 bytes each, in dozens of allocations whose memory does not
//! go back to the system when they are dropped; here, some 40 bytes.

use super::protobuf::zigzag;
use std::collections::HashMap;

/// Some ways: ids, tags and nodes, in the order they were put in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Chunk {
    ids: Vec<i64>,
    /// Where each way ends in `body`.
    ends: Vec<u32>,
    /// Of each way, how many tags it has, the texts of each and the
    /// difference of each node to the one before: numbers of 7 bits a byte.
    body: Vec<u8>,
    /// The texts of the tags, each once, end to end, and where each ends.
    texts: String,
    text_ends: Vec<u32>,
}

/// A chunk being filled.
#[derive(Default)]
pub(crate) struct ChunkWriter {
    chunk: Chunk,
    number: HashMap<Box<str>, u32>,
}

/// One of the ways of a chunk.
#[derive(Clone, Copy)]
pub(crate) struct PackedWay<'a> {
    pub(crate) id: i64,
    chunk: &'a Chunk,
    body: &'a [u8],
}

fn put(to: &mut Vec<u8>, mut x: u64) {
    while x >= 0x80 {
        to.push(x as u8 | 0x80);
        x >>= 7;
    }
    to.push(x as u8);
}

/// The number at the start of `from`, which [`put`] wrote, taken off it.
#[inline]
fn take(from: &mut &[u8]) -> u64 {
    let (mut x, mut shift) = (0, 0);
    while let Some((&b, rest)) = from.split_first() {
        *from = rest;
        x |= u64::from(b & 0x7f) << shift;
        if b < 0x80 {
            break;
        }
        shift += 7;
    }
    x
}

impl ChunkWriter {
    /// Bytes of tags and nodes, and bytes of texts, that a chunk may have and
    /// take another way: one way adds less than a block of a file to each
    /// (32 MiB), so that neither gets to 4 GiB.
    const FULL: usize = 1 << 28;

    pub(crate) fn push(&mut self, id: i64, tags: &[(&str, &str)], nodes: &[i64]) {
        let ChunkWriter { chunk, number } = self;
        put(&mut chunk.body, tags.len() as u64);
        for text in tags.iter().flat_map(|&(k, v)| [k, v]) {
            let n = match number.get(text) {
                Some(&n) => n,
                None => {
                    let n = chunk.text_ends.len() as u32;
                    chunk.texts.push_str(text);
                    let end = u32::try_from(chunk.texts.len()).expect("texts of less than 4 GiB");
                    chunk.text_ends.push(end);
                    number.insert(text.into(), n);
                    n
                }
            };
            put(&mut chunk.body, u64::from(n));
        }
        let mut last = 0i64;
        for &node in nodes {
            let d = node.wrapping_sub(last);
            put(&mut chunk.body, ((d << 1) ^ (d >> 63)) as u64);
            last = node;
        }
        chunk.ids.push(id);
        let end = u32::try_from(chunk.body.len()).expect("a chunk of less than 4 GiB");
        chunk.ends.push(end);
    }

    /// Whether another way should go to a new chunk.
    pub(crate) fn is_full(&self) -> bool {
        let chunk = &self.chunk;
        chunk.ids.len() >= 8_000
            || chunk.body.len() >= Self::FULL
            || chunk.texts.len() >= Self::FULL
    }

    pub(crate) fn finish(self) -> Chunk {
        let mut chunk = self.chunk;
        chunk.ids.shrink_to_fit();
        chunk.ends.shrink_to_fit();
        chunk.body.shrink_to_fit();
        chunk.texts.shrink_to_fit();
        chunk.text_ends.shrink_to_fit();
        chunk
    }
}

impl Chunk {
    pub(crate) fn len(&self) -> usize {
        self.ids.len()
    }

    pub(crate) fn way(&self, i: usize) -> PackedWay<'_> {
        let start = i.checked_sub(1).map_or(0, |j| self.ends[j] as usize);
        PackedWay {
            id: self.ids[i],
            chunk: self,
            body: &self.body[start..self.ends[i] as usize],
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = PackedWay<'_>> {
        (0..self.len()).map(|i| self.way(i))
    }

    fn text(&self, n: u64) -> &str {
        let n = n as usize;
        let start = n.checked_sub(1).map_or(0, |m| self.text_ends[m] as usize);
        &self.texts[start..self.text_ends[n] as usize]
    }
}

impl<'a> PackedWay<'a> {
    /// The tags, in `tags`, in the order of the file.
    pub(crate) fn tags(&self, tags: &mut Vec<(&'a str, &'a str)>) {
        tags.clear();
        let mut from = self.body;
        for _ in 0..take(&mut from) {
            let k = take(&mut from);
            tags.push((self.chunk.text(k), self.chunk.text(take(&mut from))));
        }
    }

    /// The ids of the nodes, in order.
    pub(crate) fn nodes(&self) -> impl Iterator<Item = i64> + 'a {
        let mut from = self.body;
        for _ in 0..2 * take(&mut from) {
            take(&mut from);
        }
        let mut last = 0i64;
        std::iter::from_fn(move || {
            if from.is_empty() {
                return None;
            }
            last = last.wrapping_add(zigzag(take(&mut from)));
            Some(last)
        })
    }
}

/// Ways in the order of their ids, none of the chunks empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Ways {
    pub(crate) chunks: Vec<Chunk>,
}

impl Ways {
    pub(crate) fn iter(&self) -> impl Iterator<Item = PackedWay<'_>> {
        self.chunks.iter().flat_map(Chunk::iter)
    }

    /// The chunk and place in it of the way `id`, the last when there are
    /// several.
    pub(crate) fn find(&self, id: i64) -> Option<(usize, usize)> {
        let after = self.chunks.partition_point(|c| c.ids[0] <= id);
        let c = after.checked_sub(1)?;
        let ids = &self.chunks[c].ids;
        let i = ids.partition_point(|&x| x <= id).checked_sub(1)?;
        (ids[i] == id).then_some((c, i))
    }

    pub(crate) fn get(&self, id: i64) -> Option<PackedWay<'_>> {
        let (c, i) = self.find(id)?;
        Some(self.chunks[c].way(i))
    }

    /// The ways of `chunks` that `which` names by chunk and place, in that
    /// order, which is that of their ids.
    pub(crate) fn some_of(chunks: &[Chunk], which: impl Iterator<Item = (usize, usize)>) -> Ways {
        let mut out = Vec::new();
        let mut to = ChunkWriter::default();
        let (mut tags, mut nodes) = (Vec::new(), Vec::new());
        for (c, i) in which {
            if to.is_full() {
                out.push(std::mem::take(&mut to).finish());
            }
            let way = chunks[c].way(i);
            way.tags(&mut tags);
            nodes.clear();
            nodes.extend(way.nodes());
            to.push(way.id, &tags, &nodes);
        }
        out.push(to.finish());
        out.retain(|c| c.len() > 0);
        Ways { chunks: out }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_come_out_as_they_went_in() {
        type Case<'a> = (i64, Vec<(&'a str, &'a str)>, Vec<i64>);
        let ways: Vec<Case> = vec![
            (i64::MIN, vec![], vec![]),
            (-7, vec![("name", "São João"), ("", "")], vec![1]),
            (3, vec![("name", "name"), ("name", "")], vec![5, 5, -5]),
            (3, vec![], vec![i64::MAX, i64::MIN, 0, i64::MIN, i64::MAX]),
            (
                9,
                vec![("highway", "path")],
                (0..300).map(|i| i * i).collect(),
            ),
        ];
        let mut chunks = Vec::new();
        for some in ways.chunks(2) {
            let mut to = ChunkWriter::default();
            for (id, tags, nodes) in some {
                to.push(*id, tags, nodes);
            }
            chunks.push(to.finish());
        }
        let all = Ways { chunks };
        let read = |w: PackedWay| {
            let mut tags = Vec::new();
            w.tags(&mut tags);
            let tags: Vec<(String, String)> =
                tags.iter().map(|t| (t.0.into(), t.1.into())).collect();
            (w.id, tags, w.nodes().collect::<Vec<_>>())
        };
        let given = |(id, tags, nodes): &Case| {
            let tags = tags.iter().map(|t| (t.0.into(), t.1.into())).collect();
            (*id, tags, nodes.clone())
        };
        assert!(all.iter().map(read).eq(ways.iter().map(given)));
        assert_eq!(read(all.get(3).unwrap()), given(&ways[3]));
        assert_eq!(read(all.get(i64::MIN).unwrap()), given(&ways[0]));
        assert!([-8, 0, 4, 10].iter().all(|&id| all.get(id).is_none()));
        assert!(Ways::default().get(1).is_none());

        let which = [(0, 1), (1, 1), (2, 0)];
        let some = Ways::some_of(&all.chunks, which.into_iter());
        let expected = [&ways[1], &ways[3], &ways[4]].map(given);
        assert!(some.iter().map(read).eq(expected));
        assert!(Ways::some_of(&all.chunks, std::iter::empty())
            .chunks
            .is_empty());
    }
}

//! Reader for OpenStreetMap PBF extracts.
//!
//! Reads in two passes over the data blocks, each spread over threads:
//! the first keeps the ways and relations a caller's filters accept, the
//! second fetches coordinates (and, optionally, tags) of only the nodes those
//! ways reference. Memory therefore scales with the kept network, not with
//! the extract: the file is read a blob at a time, and what is kept of it
//! is packed ([`Packed`]).
//!
//! Coordinates are kept as fixed-point integers in units of 1e-7 degrees,
//! OSM's own precision.

use super::budget::{Budget, Share};
use super::ids::{Flags, IdSet};
use super::par;
use super::protobuf::{extend_delta_sint64, extend_u64, Fields};
use super::ways::{Chunk, ChunkWriter, PackedWay, Ways};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// An error while reading a PBF file.
#[derive(Debug)]
pub enum PbfError {
    Io(std::io::Error),
    Format(String),
    /// The file holds no way a street network can be built from (an empty
    /// file, a header only, or no routable way).
    NoStreets,
    /// An error in the file at `path`.
    InFile {
        path: std::path::PathBuf,
        error: Box<PbfError>,
    },
}

impl fmt::Display for PbfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PbfError::Io(e) => write!(f, "cannot read the PBF file: {e}"),
            PbfError::Format(m) => write!(f, "malformed PBF file: {m}"),
            PbfError::NoStreets => write!(
                f,
                "no street network: the file has no way that can be walked, cycled or driven"
            ),
            PbfError::InFile { path, error } => write!(f, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for PbfError {}

impl From<std::io::Error> for PbfError {
    fn from(e: std::io::Error) -> Self {
        PbfError::Io(e)
    }
}

impl From<super::protobuf::DecodeError> for PbfError {
    fn from(e: super::protobuf::DecodeError) -> Self {
        PbfError::Format(e.0)
    }
}

type Result<T> = std::result::Result<T, PbfError>;

fn format_err<T>(msg: impl Into<String>) -> Result<T> {
    Err(PbfError::Format(msg.into()))
}

/// Tags of an element, as `(key, value)` pairs in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags(pub Vec<(String, String)>);

impl Tags {
    /// Value of `key`, if present.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn from_refs(tags: &[(&str, &str)]) -> Self {
        Tags(
            tags.iter()
                .map(|&(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        )
    }
}

/// Value of `key` in a borrowed tag list, as handed to the filters.
pub fn tag<'a>(tags: &[(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    tags.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// An OSM way: its id, tags and node ids in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub id: i64,
    pub tags: Tags,
    pub nodes: Vec<i64>,
}

/// Kind of a relation member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberKind {
    Node,
    Way,
    Relation,
}

/// The role of a relation member, of those a turn restriction has: what the
/// others say is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    From,
    Via,
    To,
    Other,
}

impl From<&str> for Role {
    fn from(role: &str) -> Self {
        match role {
            "from" => Role::From,
            "via" => Role::Via,
            "to" => Role::To,
            _ => Role::Other,
        }
    }
}

/// One member of a relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub kind: MemberKind,
    pub id: i64,
    pub role: Role,
}

/// An OSM relation, as turn restrictions have use for it: its id, its tag
/// `restriction` alone and its members in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relation {
    pub id: i64,
    pub tags: Tags,
    pub members: Vec<Member>,
}

/// A borrowed tag filter.
pub type TagFilter<'f> = &'f (dyn Fn(&[(&str, &str)]) -> bool + Sync);

/// What to keep from the file.
pub struct ReadOptions<'f> {
    /// Ways to keep; their nodes are the only ones whose coordinates are read.
    pub way_filter: TagFilter<'f>,
    /// Relations to keep (e.g. turn restrictions). `None` keeps none.
    pub relation_filter: Option<TagFilter<'f>>,
    /// Tags of referenced nodes to keep (e.g. barriers). `None` keeps none.
    pub node_tag_filter: Option<TagFilter<'f>>,
    /// Nodes to report on their own, wherever they are (e.g. park-and-ride
    /// points); `None` reports none.
    pub poi_filter: Option<TagFilter<'f>>,
    /// Ways whose node references are counted (see [`Extract::ref_counts`]);
    /// `None` counts nothing.
    pub ref_count_filter: Option<TagFilter<'f>>,
    /// Worker threads; 0 means all available cores, and more than the
    /// cores available are not used.
    pub n_threads: usize,
}

/// The part of an extract a caller asked for.
#[derive(Debug, Clone, Default)]
pub struct Extract {
    /// The ways the way filter kept, by id.
    pub ways: Vec<Way>,
    /// The relations the relation filter kept, by id.
    pub relations: Vec<Relation>,
    /// Ids of every node referenced by a kept way, sorted and unique.
    pub node_ids: Vec<i64>,
    /// Latitude of `node_ids[i]` in 1e-7 degrees; `i32::MIN` when the file
    /// does not contain the node (a way clipped at the extract boundary).
    pub lat: Vec<i32>,
    /// Longitude of `node_ids[i]` in 1e-7 degrees; `i32::MIN` when missing.
    pub lon: Vec<i32>,
    /// Tags of referenced nodes accepted by `node_tag_filter`, by node id.
    pub node_tags: Vec<(i64, Tags)>,
    /// How many times `node_ids[i]` is referenced by the ways accepted by
    /// `ref_count_filter` (kept or not), repeats within a way included, up
    /// to 2, which marks an intersection; empty when there is no such filter.
    pub ref_counts: Vec<u32>,
    /// Nodes accepted by `poi_filter`: id, latitude and longitude (1e-7
    /// degrees), sorted by id.
    pub pois: Vec<(i64, i32, i32)>,
    /// Node ids that are members of a kept relation and exist in the file,
    /// sorted.
    pub member_nodes_present: Vec<i64>,
    /// Way ids that are members of a kept relation and exist in the file
    /// (kept by `way_filter` or not), sorted.
    pub member_ways_present: Vec<i64>,
}

impl Extract {
    /// Index of `id` in `node_ids`.
    pub fn node_index(&self, id: i64) -> Option<usize> {
        self.node_ids.binary_search(&id).ok()
    }
}

/// Read an extract from a `.osm.pbf` file. Errors name the file.
pub fn read_pbf_file(path: impl AsRef<std::path::Path>, opts: &ReadOptions) -> Result<Extract> {
    let path = path.as_ref();
    PbfSource::open(path)
        .and_then(|file| read_packed(&file, opts))
        .map(Extract::from)
        .map_err(|error| PbfError::InFile {
            path: path.to_path_buf(),
            error: Box::new(error),
        })
}

/// Read an extract from the bytes of a `.osm.pbf` file.
#[cfg(test)]
pub(crate) fn read_pbf(bytes: &[u8], opts: &ReadOptions) -> Result<Extract> {
    read_packed(&PbfSource::Bytes(bytes), opts).map(Extract::from)
}

/// Where a `.osm.pbf` file is read from, a blob at a time.
pub(crate) enum PbfSource<'a> {
    Bytes(&'a [u8]),
    /// A file and its length.
    File(Mutex<std::fs::File>, u64),
    /// What was read of something that is not a file, such as a pipe, which
    /// can be read only once.
    Read(Vec<u8>),
}

impl PbfSource<'_> {
    pub(crate) fn open(path: &std::path::Path) -> Result<PbfSource<'static>> {
        let mut file = std::fs::File::open(path)?;
        let about = file.metadata()?;
        if about.is_file() {
            return Ok(PbfSource::File(Mutex::new(file), about.len()));
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(PbfSource::Read(bytes))
    }

    fn len(&self) -> u64 {
        match self {
            PbfSource::Bytes(bytes) => bytes.len() as u64,
            PbfSource::File(_, len) => *len,
            PbfSource::Read(bytes) => bytes.len() as u64,
        }
    }

    /// The `n` bytes from `at` on, which are there.
    fn get(&self, at: u64, n: usize) -> Result<Cow<'_, [u8]>> {
        // (in memory, so `at` is one of its places)
        Ok(match self {
            PbfSource::Bytes(bytes) => Cow::Borrowed(&bytes[at as usize..][..n]),
            PbfSource::Read(bytes) => Cow::Borrowed(&bytes[at as usize..][..n]),
            PbfSource::File(file, _) => {
                let mut out = vec![0; n];
                // nothing panics while the lock is held
                let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
                file.seek(SeekFrom::Start(at))?;
                file.read_exact(&mut out)?;
                Cow::Owned(out)
            }
        })
    }
}

/// Position of an element in the file: blob index, then element index in
/// the blob. Both passes decode blocks identically, so positions agree.
fn position(blob: usize, item: u32) -> u64 {
    ((blob as u64) << 32) | u64::from(item)
}

/// A node asked for on its own, as in [`Extract::pois`].
type Poi = (i64, i32, i32);

/// An [`Extract`] in little memory: what the streets of a country are built
/// from.
#[derive(Default)]
pub(crate) struct Packed {
    /// The ways the way filter kept, by id.
    pub(crate) ways: Ways,
    /// The relations the relation filter kept, by id.
    pub(crate) relations: Vec<Relation>,
    /// The nodes of the ways.
    pub(crate) node_ids: IdSet,
    /// As in [`Extract`], of each of `node_ids`.
    pub(crate) lat: Vec<i32>,
    pub(crate) lon: Vec<i32>,
    /// The nodes with tags that `node_tag_filter` accepted, in file order and
    /// each once, as ways of no nodes.
    pub(crate) node_tags: Vec<Chunk>,
    /// The nodes that the ways accepted by `ref_count_filter` reference, and
    /// those that they do twice or more; `None` when there is no such filter.
    pub(crate) referenced: Option<[Flags; 2]>,
    /// As in [`Extract`].
    pub(crate) pois: Vec<Poi>,
    pub(crate) member_nodes_present: Vec<i64>,
    pub(crate) member_ways_present: Vec<i64>,
}

/// The ids of all the nodes of `chunks`.
fn node_ids_of(chunks: &[Chunk], n_threads: usize) -> IdSet {
    IdSet::of(chunks, n_threads, |chunk, found| {
        chunk.iter().flat_map(|w| w.nodes()).for_each(found);
    })
}

/// What reading a file may take, in proportion to its bytes, and room for
/// small ones to be odd in.
struct Bounds {
    /// The bytes of its blocks once inflated, to which all that is kept of
    /// ways and nodes is in proportion. Compression may make a thousand of a
    /// byte.
    inflated: Budget,
    /// The bytes of the tags that are kept of ways and nodes, those of a text
    /// as many times as it is a tag: a block has each text once, and a tag is
    /// two small numbers, but the texts have to be told apart.
    compared: Budget,
    /// The bytes that the relations that are kept take, and the nodes asked
    /// for on their own.
    kept: Budget,
}

impl Bounds {
    fn of(file: &PbfSource) -> Self {
        let bound = |base: u64, times: u64| file.len().saturating_mul(times).saturating_add(base);
        Bounds {
            inflated: Budget::new(
                bound(INFLATED.0, INFLATED.1),
                "its blocks inflate to far more than a file of this size holds",
            ),
            compared: Budget::new(
                bound(COMPARED.0, COMPARED.1),
                "its tags repeat the same long texts over and over",
            ),
            kept: Budget::new(
                bound(KEPT.0, KEPT.1),
                "its turn restrictions and park-and-rides take far more memory than a file of \
                 this size has use for",
            ),
        }
    }
}

/// The bounds: bytes for any file, and for each of its bytes. Of the files of
/// Helsinki, Porto Alegre, Chile and Brazil, and of smaller ones, a byte
/// inflates to 1 to 2.7, has up to 1.9 of tags and up to 0.03 of what is kept
/// of relations and park-and-rides.
const INFLATED: (u64, u64) = (128 << 20, 50);
const COMPARED: (u64, u64) = (1 << 30, 100);
const KEPT: (u64, u64) = (32 << 20, 4);

fn text_of(tags: &[(&str, &str)]) -> usize {
    tags.iter().map(|(k, v)| k.len() + v.len()).sum()
}

/// A relation as it is kept, with the tag `restriction` alone, and the bytes
/// it takes.
fn relation_of(id: i64, tags: &[(&str, &str)], members: &[MemberRef]) -> (Relation, usize) {
    let kind = tag(tags, "restriction").map(|kind| ("restriction", kind));
    let tags = Tags::from_refs(kind.as_slice());
    let members = members.iter().map(|&(kind, id, role)| Member {
        kind,
        id,
        role: role.into(),
    });
    let relation = Relation {
        id,
        tags,
        members: members.collect(),
    };
    let text = kind.map_or(0, |(k, v)| {
        std::mem::size_of::<(String, String)>() + k.len() + v.len()
    });
    let members = std::mem::size_of_val(&relation.members[..]);
    let bytes = std::mem::size_of::<(u64, Relation)>() + text + members;
    (relation, bytes)
}

/// Read what `opts` asks for of a `.osm.pbf` file.
///
/// An id that appears more than once (extracts concatenated without
/// deduplication) is handled as osm-lib does in R5: the last occurrence in
/// the file replaces the earlier ones, whether or not the filters accept it,
/// while reference counts count every occurrence.
pub(crate) fn read_packed(file: &PbfSource, opts: &ReadOptions) -> Result<Packed> {
    let bounds = Bounds::of(file);
    let blobs = split_blobs(file, &bounds)?.into_iter().enumerate();
    let blobs: Vec<(usize, (u64, usize))> = blobs.collect();
    let n_threads = read_threads(opts.n_threads, blobs.len());

    // Pass 1: ways, relations and the nodes asked for on their own, with
    // their positions.
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut way_at: Vec<Vec<u64>> = Vec::new();
    let mut relations: Vec<(u64, Relation)> = Vec::new();
    let mut pois: Vec<(u64, Poi)> = Vec::new();
    par::try_in_order(
        &blobs,
        n_threads,
        |&(b, (at, len))| {
            let blob = file.get(at, len)?;
            let block = inflate(&blob)?;
            bounds.inflated.spend(block.len())?;
            let (mut ways, mut way_at) = (ChunkWriter::default(), Vec::new());
            let (mut relations, mut pois) = (Vec::new(), Vec::new());
            let mut compared = Share::of(&bounds.compared);
            let mut kept = Share::of(&bounds.kept);
            let mut at = 0u32;
            decode_block(&block, &mut |item| {
                let pos = position(b, at);
                at += 1;
                match item {
                    Item::Way { id, tags, refs } => {
                        if (opts.way_filter)(tags) && refs.len() >= 2 {
                            compared.spend(text_of(tags))?;
                            ways.push(id, tags, refs);
                            way_at.push(pos);
                        }
                    }
                    Item::Relation { id, tags, members } => {
                        if opts.relation_filter.is_some_and(|f| f(tags)) {
                            let (relation, bytes) = relation_of(id, tags, members);
                            kept.spend(bytes)?;
                            relations.push((pos, relation));
                        }
                    }
                    Item::Node { id, lat, lon, tags } => {
                        if !tags.is_empty() && opts.poi_filter.is_some_and(|f| f(tags)) {
                            kept.spend(std::mem::size_of::<(u64, Poi)>())?;
                            pois.push((pos, (id, lat, lon)));
                        }
                    }
                }
                Ok(())
            })?;
            compared.tell()?;
            kept.tell()?;
            way_at.shrink_to_fit();
            Ok((ways.finish(), way_at, relations, pois))
        },
        |(ways, at, more, more_pois)| {
            if ways.len() > 0 {
                chunks.push(ways);
                way_at.push(at);
            }
            relations.extend(more);
            pois.extend(more_pois);
            Result::Ok(())
        },
    )?;
    // By id, the last occurrence of each.
    let (ways, way_at) = in_order_of_ids(chunks, way_at);
    relations.sort_by_key(|(pos, r)| (r.id, std::cmp::Reverse(*pos)));
    relations.dedup_by_key(|(_, r)| r.id);
    pois.sort_by_key(|(pos, p)| (p.0, std::cmp::Reverse(*pos)));
    pois.dedup_by_key(|(_, p)| p.0);
    // The first way of each chunk among all of them; those that another
    // occurrence, one the filter did not keep, comes after.
    let mut first = Vec::with_capacity(ways.chunks.len());
    let mut n_ways = 0;
    for chunk in &ways.chunks {
        first.push(n_ways);
        n_ways += chunk.len();
    }
    let way_replaced = Flags::new(n_ways);
    let relation_replaced = Flags::new(relations.len());
    let any_way_replaced = AtomicBool::new(false);

    // Pass 2: coordinates of the referenced nodes.
    let node_ids = node_ids_of(&ways.chunks, n_threads);
    let n = node_ids.len();
    if u32::try_from(n).is_err() {
        return format_err("its streets have more than 2^32 nodes");
    }
    let referenced = opts
        .ref_count_filter
        .map(|_| [Flags::new(n), Flags::new(n)]);
    let member_ids = |kind: MemberKind| {
        let members = relations.iter().flat_map(|(_, r)| r.members.iter());
        let mut v: Vec<i64> = members.filter(|m| m.kind == kind).map(|m| m.id).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let member_nodes = member_ids(MemberKind::Node);
    let member_ways = member_ids(MemberKind::Way);
    let node_seen = Flags::new(member_nodes.len());
    let way_seen = Flags::new(member_ways.len());
    let (mut lat, mut lon) = (vec![i32::MIN; n], vec![i32::MIN; n]);
    let mut node_tags: Vec<Chunk> = Vec::new();
    // The nodes whose last occurrence has tags that are kept, and whether
    // any that had them was there again. The same of the nodes asked for.
    let mut tagged_last = Flags::new(n);
    let mut tags_replaced = false;
    let poi_ids = IdSet::of(&[()], 1, |(), found| {
        pois.iter().for_each(|(_, p)| found(p.0));
    });
    let poi_replaced = Flags::new(pois.len());
    par::try_in_order(
        &blobs,
        n_threads,
        |&(b, (at, len))| {
            let blob = file.get(at, len)?;
            let block = inflate(&blob)?;
            let mut coords: Vec<(u32, i32, i32, bool)> = Vec::new();
            let mut tagged = ChunkWriter::default();
            let mut compared = Share::of(&bounds.compared);
            let (mut finder, mut poi_finder) = (node_ids.finder(), poi_ids.finder());
            let mut at = 0u32;
            decode_block(&block, &mut |item| {
                let pos = position(b, at);
                at += 1;
                match item {
                    Item::Node { id, lat, lon, tags } => {
                        if let Some(i) = poi_finder.index(id) {
                            if pos > pois[i].0 {
                                poi_replaced.raise(i);
                            }
                        }
                        if let Ok(i) = member_nodes.binary_search(&id) {
                            node_seen.raise(i);
                        }
                        if let Some(i) = finder.index(id) {
                            let keep =
                                !tags.is_empty() && opts.node_tag_filter.is_some_and(|f| f(tags));
                            coords.push((i as u32, lat, lon, keep));
                            if keep {
                                compared.spend(text_of(tags))?;
                                tagged.push(id, tags, &[]);
                            }
                        }
                    }
                    Item::Way { id, tags, refs } => {
                        if let Some((c, i)) = ways.find(id) {
                            if pos > way_at[c][i] {
                                way_replaced.raise(first[c] + i);
                                any_way_replaced.store(true, Ordering::Relaxed);
                            }
                        }
                        if let Ok(i) = member_ways.binary_search(&id) {
                            way_seen.raise(i);
                        }
                        if let (Some(f), Some([once, twice])) = (opts.ref_count_filter, &referenced)
                        {
                            if f(tags) {
                                for i in refs.iter().filter_map(|&id| finder.index(id)) {
                                    if once.raise(i) {
                                        twice.raise(i);
                                    }
                                }
                            }
                        }
                    }
                    Item::Relation { id, .. } => {
                        if let Ok(i) = relations.binary_search_by_key(&id, |(_, r)| r.id) {
                            if pos > relations[i].0 {
                                relation_replaced.raise(i);
                            }
                        }
                    }
                }
                Ok(())
            })?;
            compared.tell()?;
            Ok((coords, tagged.finish()))
        },
        |(coords, tagged)| {
            for (i, y, x, has_tags) in coords {
                let i = i as usize;
                (lat[i], lon[i]) = (y, x);
                let had_tags = tagged_last.get(i);
                tags_replaced |= had_tags;
                if has_tags != had_tags {
                    tagged_last.set(i, has_tags);
                }
            }
            if tagged.len() > 0 {
                node_tags.push(tagged);
            }
            Result::Ok(())
        },
    )?;
    if tags_replaced {
        node_tags = last_of_each(&node_tags, &node_ids, &tagged_last);
    }
    let present = |ids: Vec<i64>, seen: Flags| -> Vec<i64> {
        let there = ids.into_iter().enumerate().filter(|(i, _)| seen.get(*i));
        there.map(|(_, id)| id).collect()
    };
    let ways = if any_way_replaced.into_inner() {
        let all = (0..).zip(&ways.chunks);
        let all = all.flat_map(|(c, chunk)| (0..chunk.len()).map(move |i| (c, i)));
        Ways::some_of(
            &ways.chunks,
            all.filter(|&(c, i)| !way_replaced.get(first[c] + i)),
        )
    } else {
        ways
    };
    let relations = relations.into_iter().enumerate();
    Ok(Packed {
        ways,
        relations: relations
            .filter(|(i, _)| !relation_replaced.get(*i))
            .map(|(_, (_, r))| r)
            .collect(),
        node_ids,
        lat,
        lon,
        node_tags,
        referenced,
        pois: pois
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !poi_replaced.get(*i))
            .map(|(_, (_, p))| p)
            .collect(),
        member_nodes_present: present(member_nodes, node_seen),
        member_ways_present: present(member_ways, way_seen),
    })
}

/// Of the nodes with tags in `chunks`, in the order of the file, the last
/// occurrence of each that is `tagged` still, by its place among `ids`.
fn last_of_each(chunks: &[Chunk], ids: &IdSet, tagged: &Flags) -> Vec<Chunk> {
    let all = || {
        let chunks = (0..).zip(chunks);
        chunks.flat_map(|(c, chunk)| (0..).zip(chunk.iter()).map(move |(i, n)| (n.id, (c, i))))
    };
    let last: HashMap<i64, (usize, usize)> = all().collect();
    let mut finder = ids.finder();
    let kept = all().filter(|(id, at)| {
        let is_tagged = finder.index(*id).is_some_and(|i| tagged.get(i));
        is_tagged && last[id] == *at
    });
    Ways::some_of(chunks, kept.map(|(_, at)| at)).chunks
}

/// The ways of `chunks`, in the order of the file, and their positions there
/// by their ids: of those of one id, the last alone.
fn in_order_of_ids(chunks: Vec<Chunk>, at: Vec<Vec<u64>>) -> (Ways, Vec<Vec<u64>>) {
    let ways = Ways { chunks };
    let mut last = None;
    let sorted = ways.iter().all(|w| last.replace(w.id) < Some(w.id));
    if sorted {
        return (ways, at); // as nearly every file is
    }
    let all = (0..).zip(&ways.chunks).flat_map(|(c, chunk)| {
        let ids = (0..).zip(chunk.iter());
        ids.map(move |(i, way)| (way.id, std::cmp::Reverse((c, i))))
    });
    let mut all: Vec<(i64, std::cmp::Reverse<(usize, usize)>)> = all.collect();
    all.sort_unstable();
    all.dedup_by_key(|x| x.0);
    let which = || all.iter().map(|x| x.1 .0);
    let ordered = Ways::some_of(&ways.chunks, which());
    let mut positions = which().map(|(c, i)| at[c][i]);
    let at = ordered.chunks.iter();
    let at = at.map(|c| positions.by_ref().take(c.len()).collect());
    let at = at.collect();
    (ordered, at)
}

impl From<Packed> for Extract {
    fn from(p: Packed) -> Self {
        let mut found = Vec::new();
        let mut way = |w: PackedWay| {
            // (borrowed from a chunk, which the vector does not outlive)
            let mut tags = Vec::new();
            w.tags(&mut tags);
            found.extend(w.nodes());
            Way {
                id: w.id,
                tags: Tags::from_refs(&tags),
                nodes: w.nodes().collect(),
            }
        };
        let ways: Vec<Way> = p.ways.iter().map(&mut way).collect();
        // nodes referenced only by the replaced occurrences of ways go too
        found.sort_unstable();
        found.dedup();
        let kept: Vec<usize> = {
            let mut finder = p.node_ids.finder();
            found.iter().filter_map(|&id| finder.index(id)).collect()
        };
        let count = |[once, twice]: &[Flags; 2]| {
            let count = |&i: &usize| u32::from(once.get(i)) + u32::from(twice.get(i));
            kept.iter().map(count).collect()
        };
        let mut tagged = Vec::new();
        let mut node_tags: Vec<(i64, Tags)> = Vec::new();
        let nodes = p.node_tags.iter().flat_map(Chunk::iter);
        for node in nodes.filter(|node| found.binary_search(&node.id).is_ok()) {
            node.tags(&mut tagged);
            node_tags.push((node.id, Tags::from_refs(&tagged)));
        }
        node_tags.sort_by_key(|(id, _)| *id);
        Extract {
            ways,
            relations: p.relations,
            lat: kept.iter().map(|&i| p.lat[i]).collect(),
            lon: kept.iter().map(|&i| p.lon[i]).collect(),
            node_tags,
            ref_counts: p.referenced.as_ref().map_or_else(Vec::new, count),
            node_ids: found,
            pois: p.pois,
            member_nodes_present: p.member_nodes_present,
            member_ways_present: p.member_ways_present,
        }
    }
}

/// An extract made by hand, for the tests, which may not be in order nor
/// have what it says. Without reference counts, they are those of its own
/// ways that are not buildings; a node without a latitude or a longitude
/// is taken as absent from the file.
#[cfg(test)]
impl From<Extract> for Packed {
    fn from(mut ex: Extract) -> Self {
        ex.ways.sort_by_key(|w| w.id);
        ex.relations.sort_by_key(|r| r.id);
        fn refs(t: &Tags) -> Vec<(&str, &str)> {
            t.0.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
        }
        let chunk = |ways: &[Way]| {
            let mut to = ChunkWriter::default();
            for w in ways {
                to.push(w.id, &refs(&w.tags), &w.nodes);
            }
            to.finish()
        };
        let mut tagged = ChunkWriter::default();
        for (id, tags) in &ex.node_tags {
            tagged.push(*id, &refs(tags), &[]);
        }
        let ids = [ex.node_ids.clone()];
        let node_ids = IdSet::of(&ids, 1, |ids, found| ids.iter().for_each(|&id| found(id)));
        let n = node_ids.len();
        let mut finder = node_ids.finder();
        let (mut lat, mut lon) = (vec![i32::MIN; n], vec![i32::MIN; n]);
        for (&id, (&y, &x)) in ex.node_ids.iter().zip(ex.lat.iter().zip(&ex.lon)) {
            let i = finder.index(id).expect("one of the set");
            if y != i32::MIN && x != i32::MIN {
                (lat[i], lon[i]) = (y, x);
            }
        }
        let mut counts = [Flags::new(n), Flags::new(n)];
        if ex.ref_counts.len() == ex.node_ids.len() {
            for (&id, &count) in ex.node_ids.iter().zip(&ex.ref_counts) {
                let i = finder.index(id).expect("one of the set");
                counts[0].set(i, count >= 1);
                counts[1].set(i, count >= 2);
            }
        } else {
            let counted = ex.ways.iter().filter(|w| w.tags.get("building").is_none());
            for id in counted.flat_map(|w| &w.nodes) {
                if let Some(i) = finder.index(*id) {
                    if counts[0].raise(i) {
                        counts[1].raise(i);
                    }
                }
            }
        }
        Packed {
            // few in each, to go from one to another often
            ways: Ways {
                chunks: ex.ways.chunks(7).map(chunk).collect(),
            },
            relations: ex.relations,
            node_ids,
            lat,
            lon,
            node_tags: vec![tagged.finish()],
            referenced: Some(counts),
            pois: ex.pois,
            member_nodes_present: ex.member_nodes_present,
            member_ways_present: ex.member_ways_present,
        }
    }
}

/// Where the payloads of the `OSMData` blobs of the file are, checking the
/// header's required features on the way.
fn split_blobs(file: &PbfSource, bounds: &Bounds) -> Result<Vec<(u64, usize)>> {
    // Whether the file has `n` bytes from `at` on; sizes come from the file.
    let size = file.len();
    let there = |at: u64, n: u64| at.checked_add(n).is_some_and(|end| end <= size);
    let mut out = Vec::new();
    let mut pos = 0u64;
    while pos < size {
        if !there(pos, 4) {
            return format_err("truncated blob header length");
        }
        let len_bytes = file.get(pos, 4)?;
        let header_len = u32::from_be_bytes(len_bytes[..].try_into().expect("4 bytes")) as usize;
        if header_len > MAX_HEADER_SIZE {
            return format_err("blob header larger than 64 KiB");
        }
        pos += 4;
        if !there(pos, header_len as u64) {
            return format_err("truncated blob header");
        }
        let header = file.get(pos, header_len)?;
        pos += header_len as u64;
        let mut kind: &[u8] = b"";
        let mut data_size = None;
        for f in Fields::new(&header) {
            match f? {
                (1, v) => kind = v.as_bytes()?,
                (3, v) => data_size = Some(v.as_u64()?),
                _ => {}
            }
        }
        let Some(data_size) = data_size else {
            return format_err("blob header without datasize");
        };
        let len = usize::try_from(data_size).ok();
        let Some(len) = len.filter(|_| there(pos, data_size)) else {
            return format_err(format!(
                "blob of {data_size} bytes runs past the end of the file"
            ));
        };
        match kind {
            b"OSMHeader" => {
                let blob = file.get(pos, len)?;
                let block = inflate(&blob)?;
                bounds.inflated.spend(block.len())?;
                check_header(&block)?;
            }
            b"OSMData" => out.push((pos, len)),
            _ => {} // unknown blob types are skipped, as the format allows
        }
        pos += data_size;
    }
    Ok(out)
}

fn check_header(block: &[u8]) -> Result<()> {
    for f in Fields::new(block) {
        if let (4, v) = f? {
            let feature = String::from_utf8_lossy(v.as_bytes()?);
            if !matches!(feature.as_ref(), "OsmSchema-V0.6" | "DenseNodes") {
                return format_err(format!("unsupported required feature '{feature}'"));
            }
        }
    }
    Ok(())
}

/// Largest uncompressed block the PBF specification allows.
const MAX_BLOCK_SIZE: usize = 32 << 20;
/// Largest blob header the PBF specification allows.
const MAX_HEADER_SIZE: usize = 64 << 10;

/// Decompress a `Blob` message into the block it carries. Sizes are bounded
/// by the specification, so a hostile file cannot ask for a huge allocation.
fn inflate(blob: &[u8]) -> Result<Cow<'_, [u8]>> {
    let mut raw_size = None;
    for f in Fields::new(blob) {
        match f? {
            (1, v) => {
                let raw = v.as_bytes()?;
                if raw.len() > MAX_BLOCK_SIZE {
                    return format_err("raw blob larger than 32 MiB");
                }
                return Ok(Cow::Borrowed(raw));
            }
            (2, v) => {
                let n = v.as_u64()?;
                if n > MAX_BLOCK_SIZE as u64 {
                    return format_err(format!("blob raw_size {n} exceeds 32 MiB"));
                }
                raw_size = Some(n as usize);
            }
            (3, v) => {
                let out = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
                    v.as_bytes()?,
                    raw_size.unwrap_or(MAX_BLOCK_SIZE),
                )
                .map_err(|e| PbfError::Format(format!("zlib: {e:?}")))?;
                if raw_size.is_some_and(|n| n != out.len()) {
                    return format_err("decompressed blob size differs from raw_size");
                }
                return Ok(Cow::Owned(out));
            }
            (4 | 6 | 7, _) => {
                return format_err("only raw and zlib blobs are supported (found lzma/lz4/zstd)")
            }
            _ => {}
        }
    }
    format_err("blob without data")
}

/// A member of a relation and its role.
type MemberRef<'s> = (MemberKind, i64, &'s str);

/// One element of a primitive block, with its texts borrowed from the string
/// table of the block, which they may be the same of as often as they like.
enum Item<'s, 't> {
    Node {
        id: i64,
        lat: i32,
        lon: i32,
        tags: &'t [(&'s str, &'s str)],
    },
    Way {
        id: i64,
        tags: &'t [(&'s str, &'s str)],
        refs: &'t [i64],
    },
    Relation {
        id: i64,
        tags: &'t [(&'s str, &'s str)],
        members: &'t [MemberRef<'s>],
    },
}

/// What is done with each element.
type Visit<'v> = &'v mut dyn FnMut(Item) -> Result<()>;

struct BlockParams {
    granularity: i64,
    lat_offset: i64,
    lon_offset: i64,
}

impl BlockParams {
    /// Latitude and longitude of node `id` in 1e-7 degrees, from the values
    /// of the file. An error unless they are of a place on Earth.
    #[inline]
    fn place(&self, id: i64, lat: i64, lon: i64) -> Result<(i32, i32)> {
        let fixed = |offset: i64, value: i64, most: i32| {
            let nano = self.granularity.checked_mul(value)?.checked_add(offset)?;
            to_e7(nano).filter(|x| (-most..=most).contains(x))
        };
        let lat_e7 = fixed(self.lat_offset, lat, 900_000_000);
        let lon_e7 = fixed(self.lon_offset, lon, 1_800_000_000);
        lat_e7.zip(lon_e7).ok_or_else(|| {
            let wrong = match lat_e7 {
                None => ("latitude", self.lat_offset, lat),
                Some(_) => ("longitude", self.lon_offset, lon),
            };
            let (which, offset, value) = wrong;
            PbfError::Format(format!(
                "node {id}: {which} out of range (offset {offset}, granularity {}, value {value})",
                self.granularity
            ))
        })
    }
}

/// Nanodegrees to 1e-7 degrees, rounded half away from zero.
#[inline]
fn to_e7(nano: i64) -> Option<i32> {
    let q = if nano >= 0 {
        nano.checked_add(50)? / 100
    } else {
        nano.checked_sub(50)? / 100
    };
    i32::try_from(q).ok()
}

fn decode_block(block: &[u8], visit: Visit) -> Result<()> {
    let mut strings: Vec<Cow<str>> = Vec::new();
    let mut groups: Vec<&[u8]> = Vec::new();
    let mut params = BlockParams {
        granularity: 100,
        lat_offset: 0,
        lon_offset: 0,
    };
    for f in Fields::new(block) {
        match f? {
            (1, v) => {
                for s in Fields::new(v.as_bytes()?) {
                    if let (1, sv) = s? {
                        strings.push(String::from_utf8_lossy(sv.as_bytes()?));
                    }
                }
            }
            (2, v) => groups.push(v.as_bytes()?),
            (17, v) => params.granularity = v.as_i64()?,
            (19, v) => params.lat_offset = v.as_i64()?,
            (20, v) => params.lon_offset = v.as_i64()?,
            _ => {}
        }
    }
    if params.granularity <= 0 {
        return format_err(format!(
            "block granularity {} is not positive",
            params.granularity
        ));
    }
    let st = |i: u64| -> Result<&str> {
        let text = usize::try_from(i).ok().and_then(|i| strings.get(i));
        text.map(|s| s.as_ref())
            .ok_or_else(|| PbfError::Format(format!("string index {i} out of range")))
    };
    let mut tags: Vec<(&str, &str)> = Vec::new();
    let mut members = Vec::new();
    for group in groups {
        for f in Fields::new(group) {
            let (field, v) = f?;
            let msg = match v {
                super::protobuf::Value::Bytes(b) => b,
                _ => continue,
            };
            match field {
                1 => decode_node(msg, &params, &st, &mut tags, visit)?,
                2 => decode_dense(msg, &params, &st, &mut tags, visit)?,
                3 => decode_way(msg, &st, &mut tags, visit)?,
                4 => decode_relation(msg, &st, (&mut tags, &mut members), visit)?,
                _ => {}
            }
        }
    }
    Ok(())
}

fn keys_vals<'s>(
    keys: &[u64],
    vals: &[u64],
    st: &dyn Fn(u64) -> Result<&'s str>,
    tags: &mut Vec<(&'s str, &'s str)>,
) -> Result<()> {
    if keys.len() != vals.len() {
        return format_err("keys and vals of different lengths");
    }
    tags.clear();
    for (&k, &v) in keys.iter().zip(vals) {
        tags.push((st(k)?, st(v)?));
    }
    Ok(())
}

/// The id of an element, which every one has.
fn with_id(kind: &str, id: Option<i64>) -> Result<i64> {
    id.ok_or_else(|| PbfError::Format(format!("a {kind} without an id")))
}

fn decode_node<'s>(
    msg: &[u8],
    p: &BlockParams,
    st: &dyn Fn(u64) -> Result<&'s str>,
    tags: &mut Vec<(&'s str, &'s str)>,
    visit: Visit,
) -> Result<()> {
    let (mut id, mut lat, mut lon) = (None, None, None);
    let (mut keys, mut vals) = (Vec::new(), Vec::new());
    for f in Fields::new(msg) {
        match f? {
            (1, v) => id = Some(v.as_sint64()?),
            (2, v) => extend_u64(&mut keys, v)?,
            (3, v) => extend_u64(&mut vals, v)?,
            (8, v) => lat = Some(v.as_sint64()?),
            (9, v) => lon = Some(v.as_sint64()?),
            _ => {}
        }
    }
    let id = with_id("node", id)?;
    let (Some(lat), Some(lon)) = (lat, lon) else {
        return format_err(format!("node {id} has no latitude or no longitude"));
    };
    keys_vals(&keys, &vals, st, tags)?;
    let (lat, lon) = p.place(id, lat, lon)?;
    visit(Item::Node { id, lat, lon, tags })
}

fn decode_dense<'s>(
    msg: &[u8],
    p: &BlockParams,
    st: &dyn Fn(u64) -> Result<&'s str>,
    tags: &mut Vec<(&'s str, &'s str)>,
    visit: Visit,
) -> Result<()> {
    let (mut ids, mut lats, mut lons) = (Vec::new(), Vec::new(), Vec::new());
    let mut kv = Vec::new();
    for f in Fields::new(msg) {
        match f? {
            (1, v) => extend_delta_sint64(&mut ids, v)?,
            (8, v) => extend_delta_sint64(&mut lats, v)?,
            (9, v) => extend_delta_sint64(&mut lons, v)?,
            (10, v) => extend_u64(&mut kv, v)?,
            _ => {}
        }
    }
    if lats.len() != ids.len() || lons.len() != ids.len() {
        return format_err("dense nodes with mismatched id/lat/lon lengths");
    }
    // keys_vals: for each node, (key, val)* then a 0; empty when no node has tags.
    let mut kv = kv.into_iter();
    for i in 0..ids.len() {
        tags.clear();
        while let Some(k) = kv.next().filter(|&k| k != 0) {
            let Some(v) = kv.next() else {
                return format_err("dense keys_vals ends inside a pair");
            };
            tags.push((st(k)?, st(v)?));
        }
        let id = ids[i];
        let (lat, lon) = p.place(id, lats[i], lons[i])?;
        visit(Item::Node { id, lat, lon, tags })?;
    }
    Ok(())
}

fn decode_way<'s>(
    msg: &[u8],
    st: &dyn Fn(u64) -> Result<&'s str>,
    tags: &mut Vec<(&'s str, &'s str)>,
    visit: Visit,
) -> Result<()> {
    let mut id = None;
    let (mut keys, mut vals, mut refs) = (Vec::new(), Vec::new(), Vec::new());
    for f in Fields::new(msg) {
        match f? {
            (1, v) => id = Some(v.as_i64()?),
            (2, v) => extend_u64(&mut keys, v)?,
            (3, v) => extend_u64(&mut vals, v)?,
            (8, v) => extend_delta_sint64(&mut refs, v)?,
            _ => {}
        }
    }
    keys_vals(&keys, &vals, st, tags)?;
    visit(Item::Way {
        id: with_id("way", id)?,
        tags,
        refs: &refs,
    })
}

fn decode_relation<'s>(
    msg: &[u8],
    st: &dyn Fn(u64) -> Result<&'s str>,
    (tags, members): (&mut Vec<(&'s str, &'s str)>, &mut Vec<MemberRef<'s>>),
    visit: Visit,
) -> Result<()> {
    let mut id = None;
    let (mut keys, mut vals) = (Vec::new(), Vec::new());
    let (mut roles, mut memids, mut types) = (Vec::new(), Vec::new(), Vec::new());
    for f in Fields::new(msg) {
        match f? {
            (1, v) => id = Some(v.as_i64()?),
            (2, v) => extend_u64(&mut keys, v)?,
            (3, v) => extend_u64(&mut vals, v)?,
            (8, v) => extend_u64(&mut roles, v)?,
            (9, v) => extend_delta_sint64(&mut memids, v)?,
            (10, v) => extend_u64(&mut types, v)?,
            _ => {}
        }
    }
    if roles.len() != memids.len() || types.len() != memids.len() {
        return format_err("relation members with mismatched lengths");
    }
    members.clear();
    for i in 0..memids.len() {
        let kind = match types[i] {
            0 => MemberKind::Node,
            1 => MemberKind::Way,
            2 => MemberKind::Relation,
            t => return format_err(format!("unknown member type {t}")),
        };
        members.push((kind, memids[i], st(roles[i])?));
    }
    keys_vals(&keys, &vals, st, tags)?;
    let id = with_id("relation", id)?;
    visit(Item::Relation { id, tags, members })
}

/// Threads for reading `n_blobs` blobs when `requested` were asked for (0 =
/// all cores): at most one per core and per blob, as the routing functions
/// do. The extract does not depend on it.
pub(crate) fn read_threads(requested: usize, n_blobs: usize) -> usize {
    crate::street::router::worker_threads(requested, n_blobs)
}

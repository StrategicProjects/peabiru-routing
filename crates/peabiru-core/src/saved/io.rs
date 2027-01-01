//! The primitives of the saved-network format: a buffer the tables of a
//! section are written to, a reader that checks every length against the
//! bytes left, and the checksum.
//!
//! Everything is little-endian, whatever the machine (numbers go through
//! `to_le_bytes` / `from_le_bytes`, which compile to plain copies on
//! little-endian targets and swap the bytes on big-endian ones). Every
//! item starts at a multiple of 8 bytes from the start of its section,
//! and so, with the 64-byte header and the 16-byte section headers, of
//! the file.

use crate::flat::{Flat, Held, Plain};

/// Why a saved network cannot be read, as a phrase for the error message.
pub(crate) type Bad = String;
/// The result of reading part of a saved network.
pub(crate) type Read<T> = Result<T, Bad>;

/// The checksum of a saved network, over the 8-byte little-endian words of
/// the data (every part of a file is a whole number of words). It is one of
/// two, by the version of the format. In both each step is a bijection of the
/// state for a given word, and of the word for a given state, so two inputs
/// that differ in a single word never have the same checksum.
#[derive(Clone, Copy)]
pub(crate) struct Checksum {
    state: u64,
    mixed: bool,
}

/// The factors of a round of XXH64.
const ROUND: [u64; 2] = [0xc2b2_ae3d_27d4_eb4f, 0x9e37_79b1_85eb_ca87];

impl Checksum {
    /// That of formats 1 and 2, the first of which released versions of
    /// peabiru write and read: 64-bit FNV-1a, a word at a time. What a
    /// multiplication does to a bit never comes down to lower ones, so this
    /// does not see every change of two words or more: the highest bit of a
    /// word changes the highest bit of the state and nothing else, and that
    /// of any other word changes it back.
    pub(crate) fn plain() -> Self {
        Checksum {
            state: 0xcbf2_9ce4_8422_2325,
            mixed: false,
        }
    }

    /// That of the later ones: the round that XXH64 has for each of its
    /// lanes, here one after the other in a single lane. The rotation between
    /// two multiplications brings the high bits down, so what a changed bit
    /// does to the state after the next word is no longer what another bit
    /// can undo: no two bits of neighbouring words cancel out, and two
    /// changes farther apart do as often as two numbers of 64 bits
    /// drawn at random are the same.
    pub(crate) fn mixed() -> Self {
        Checksum {
            mixed: true,
            ..Checksum::plain()
        }
    }

    /// Add `bytes`, whose length is a multiple of 8.
    pub(crate) fn update(&mut self, bytes: &[u8]) {
        debug_assert_eq!(bytes.len() % 8, 0);
        let words = bytes
            .chunks_exact(8)
            .map(|w| u64::from_le_bytes(w.try_into().expect("8 bytes")));
        self.state = if self.mixed {
            words.fold(self.state, |h, w| {
                h.wrapping_add(w.wrapping_mul(ROUND[0]))
                    .rotate_left(31)
                    .wrapping_mul(ROUND[1])
            })
        } else {
            words.fold(self.state, |h, w| {
                (h ^ w).wrapping_mul(0x0000_0100_0000_01b3)
            })
        };
    }

    pub(crate) fn value(self) -> u64 {
        // spread the high bits once more
        self.state ^ (self.state >> 32)
    }
}

/// A number stored in a fixed number of little-endian bytes.
pub(crate) trait Le: Copy {
    const SIZE: usize;
    fn put(self, to: &mut [u8]);
    fn get(from: &[u8]) -> Self;
}

macro_rules! le {
    ($($t:ty),*) => {$(
        impl Le for $t {
            const SIZE: usize = std::mem::size_of::<$t>();
            #[inline]
            fn put(self, to: &mut [u8]) {
                to.copy_from_slice(&self.to_le_bytes());
            }
            #[inline]
            fn get(from: &[u8]) -> Self {
                <$t>::from_le_bytes(from.try_into().expect("the size of the type"))
            }
        }
    )*};
}
le!(u8, i8, i16, u32, i32, u64, i64, f32, f64);

/// Numbers that are read together, one after the other.
impl<T: Le + Default, const N: usize> Le for [T; N] {
    const SIZE: usize = N * T::SIZE;
    #[inline]
    fn put(self, to: &mut [u8]) {
        for (x, to) in self.into_iter().zip(to.chunks_exact_mut(T::SIZE)) {
            x.put(to);
        }
    }
    #[inline]
    fn get(from: &[u8]) -> Self {
        let mut all = [T::default(); N];
        for (x, from) in all.iter_mut().zip(from.chunks_exact(T::SIZE)) {
            *x = T::get(from);
        }
        all
    }
}

/// Where the bytes of a section go: called with a whole number of
/// words at a time.
pub(crate) type Out<'a> = &'a mut dyn FnMut(&[u8]) -> std::io::Result<()>;

/// The body of a section being written. The tables are handed on a
/// block at a time ([`BLOCK`] bytes or so), so that the largest table of
/// a network is never held whole as bytes besides the network itself.
pub(crate) struct Sink<'a> {
    buf: Vec<u8>,
    /// Bytes handed on so far.
    passed: u64,
    /// Where they go; `None` keeps them all in `buf`.
    out: Option<Out<'a>>,
    /// The first error of `out`, after which nothing more is handed on.
    error: Option<std::io::Error>,
}

/// Bytes gathered before they are handed on.
const BLOCK: usize = 1 << 20;

impl Default for Sink<'_> {
    /// A sink that keeps its bytes ([`Sink::into_bytes`]).
    fn default() -> Self {
        Sink {
            buf: Vec::new(),
            passed: 0,
            out: None,
            error: None,
        }
    }
}

impl<'a> Sink<'a> {
    /// A sink that hands its bytes on to `out`.
    pub(crate) fn to(out: Out<'a>) -> Self {
        Sink {
            buf: Vec::new(),
            passed: 0,
            out: Some(out),
            error: None,
        }
    }

    /// The bytes of a sink that keeps them.
    #[cfg(test)]
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// Hand on what is left; the length of the section, or the first
    /// error of the output.
    pub(crate) fn finish(mut self) -> std::io::Result<u64> {
        self.pass(0);
        match self.error {
            Some(e) => Err(e),
            None => Ok(self.passed + self.buf.len() as u64),
        }
    }

    /// Hand the buffer on once it holds `at_least` bytes (always a whole
    /// number of words when this is called).
    fn pass(&mut self, at_least: usize) {
        if self.buf.len() < at_least.max(1) {
            return;
        }
        if let Some(out) = self.out.as_mut() {
            debug_assert_eq!(self.buf.len() % 8, 0);
            if self.error.is_none() {
                self.error = out(&self.buf).err();
            }
            self.passed += self.buf.len() as u64;
            self.buf.clear();
        }
    }

    fn pad(&mut self) {
        let n = self.buf.len().next_multiple_of(8);
        self.buf.resize(n, 0);
        self.pass(BLOCK);
    }

    pub(crate) fn u64(&mut self, x: u64) {
        self.buf.extend_from_slice(&x.to_le_bytes());
    }

    pub(crate) fn len(&mut self, n: usize) {
        self.u64(n as u64);
    }

    pub(crate) fn i64(&mut self, x: i64) {
        self.buf.extend_from_slice(&x.to_le_bytes());
    }

    pub(crate) fn bool(&mut self, x: bool) {
        self.u64(u64::from(x));
    }

    /// A vector of numbers: its length, then its values in bulk.
    pub(crate) fn vec<T: Le>(&mut self, v: &[T]) {
        self.column(v.len(), v.iter().copied());
    }

    /// A vector of `n` numbers computed one by one.
    pub(crate) fn column<T: Le>(&mut self, n: usize, mut values: impl Iterator<Item = T>) {
        self.len(n);
        // a whole number of words per block, whatever the size of a value
        let per_block = BLOCK / 8;
        let mut left = n;
        while left > 0 {
            let now = left.min(per_block);
            let start = self.buf.len();
            self.buf.resize(start + now * T::SIZE, 0);
            let mut written = 0;
            for (to, x) in self.buf[start..]
                .chunks_exact_mut(T::SIZE)
                .zip(values.by_ref())
            {
                x.put(to);
                written += 1;
            }
            assert_eq!(written, now, "a column shorter than announced");
            left -= now;
            if left > 0 {
                self.pass(BLOCK);
            }
        }
        self.pad();
    }

    pub(crate) fn bools(&mut self, n: usize, values: impl Iterator<Item = bool>) {
        self.column(n, values.map(u8::from));
    }

    /// The offsets of `n` lists laid end to end: `n + 1` numbers, from 0
    /// to their total length.
    pub(crate) fn offsets(&mut self, n: usize, lengths: impl Iterator<Item = usize>) {
        let mut at = 0u64;
        let ends = lengths.map(|l| {
            at += l as u64;
            at
        });
        self.column(n + 1, std::iter::once(0u64).chain(ends));
    }

    /// Texts: their offsets, then their UTF-8 bytes end to end.
    pub(crate) fn strings<'s>(&mut self, n: usize, texts: impl Iterator<Item = &'s str> + Clone) {
        self.offsets(n, texts.clone().map(str::len));
        let total = texts.clone().map(str::len).sum();
        self.column(total, texts.flat_map(str::bytes));
    }

    /// Texts that may be absent: which are there, then those.
    pub(crate) fn opt_strings<'s>(
        &mut self,
        n: usize,
        texts: impl Iterator<Item = Option<&'s str>> + Clone,
    ) {
        self.bools(n, texts.clone().map(|t| t.is_some()));
        self.strings(n, texts.map(|t| t.unwrap_or("")));
    }
}

/// The body of a section being read. Nothing is allocated from a length
/// that the bytes left do not cover.
pub(crate) struct Source<'a> {
    buf: &'a [u8],
    pos: usize,
    /// The same bytes, when the tables are to be used where they are.
    held: Option<Held<'a>>,
    checks: bool,
}

fn truncated() -> Bad {
    "a table ends before its announced length".to_string()
}

impl<'a> Source<'a> {
    /// A section to be copied from, every value checked.
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        Source {
            buf,
            pos: 0,
            held: None,
            checks: true,
        }
    }

    /// A section whose tables are used where they are ([`Source::flat`]).
    /// Without `checks`, only what takes no time that grows with them is to
    /// be looked at.
    pub(crate) fn held(held: Held<'a>, checks: bool) -> Self {
        Source {
            buf: held.bytes(),
            pos: 0,
            held: Some(held),
            checks,
        }
    }

    /// Whether the values of the large tables are to be checked, and not
    /// only how many they are.
    pub(crate) fn checks(&self) -> bool {
        self.checks
    }

    /// An error unless the whole section was read.
    pub(crate) fn end(&self) -> Read<()> {
        if self.pos == self.buf.len() {
            Ok(())
        } else {
            Err("a section is longer than its tables".to_string())
        }
    }

    fn take(&mut self, n: usize) -> Read<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or_else(truncated)?;
        let s = self.buf.get(self.pos..end).ok_or_else(truncated)?;
        self.pos = end;
        Ok(s)
    }

    fn skip_pad(&mut self) -> Read<()> {
        let n = self.pos.next_multiple_of(8) - self.pos;
        let pad = self.take(n)?;
        if self.checks && pad.iter().any(|&b| b != 0) {
            return Err("padding that is not zero".to_string());
        }
        Ok(())
    }

    pub(crate) fn u64(&mut self) -> Read<u64> {
        Ok(u64::get(self.take(8)?))
    }

    pub(crate) fn i64(&mut self) -> Read<i64> {
        Ok(i64::get(self.take(8)?))
    }

    pub(crate) fn bool(&mut self) -> Read<bool> {
        match self.u64()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err("a flag that is neither 0 nor 1".to_string()),
        }
    }

    /// A count of items of `size` bytes each, which the bytes left cover.
    fn count(&mut self, size: usize) -> Read<usize> {
        let n = usize::try_from(self.u64()?).map_err(|_| truncated())?;
        let bytes = n.checked_mul(size).ok_or_else(truncated)?;
        if bytes > self.buf.len() - self.pos {
            return Err(truncated());
        }
        Ok(n)
    }

    /// A vector of numbers, of any length.
    pub(crate) fn vec<T: Le>(&mut self) -> Read<Vec<T>> {
        let n = self.count(T::SIZE)?;
        let bytes = self.take(n * T::SIZE)?;
        let v = bytes.chunks_exact(T::SIZE).map(T::get).collect();
        self.skip_pad()?;
        Ok(v)
    }

    /// An array of the network: used where it is in a saved network opened
    /// in place, a copy otherwise.
    pub(crate) fn flat<T: Plain>(&mut self) -> Read<Flat<T>> {
        let n = self.count(T::SIZE)?;
        self.flat_bytes(n * T::SIZE)
    }

    /// An array of the network that must have `n` values; `what` names it
    /// in the error.
    pub(crate) fn flat_of<T: Plain>(&mut self, n: usize, what: &str) -> Read<Flat<T>> {
        let v = self.flat()?;
        if v.len() != n {
            return Err(format!("{what}: {} values for {n}", v.len()));
        }
        Ok(v)
    }

    /// An array of the network whose length is given in numbers, `N` for
    /// each of its values.
    pub(crate) fn flat_rows<T: Le, const N: usize>(&mut self, what: &str) -> Read<Flat<[T; N]>>
    where
        [T; N]: Plain,
    {
        let n = self.count(T::SIZE)?;
        if n % N != 0 {
            return Err(format!("{what}: {n} values in records of {N}"));
        }
        self.flat_bytes(n * T::SIZE)
    }

    /// The array of the next `n` bytes, a whole number of its values.
    fn flat_bytes<T: Plain>(&mut self, n: usize) -> Read<Flat<T>> {
        let start = self.pos;
        let bytes = self.take(n)?;
        self.skip_pad()?;
        let held = self.held.and_then(|h| h.get(start..start + n));
        Ok(match held {
            Some(held) => Flat::held(held),
            None => Flat::copied(bytes),
        })
    }

    /// A table of `n` numbers left where it is, to read one by one
    /// (for the large tables that are not kept as plain vectors, so that
    /// no copy of them is made on the way).
    pub(crate) fn column<T: Le>(&mut self, n: usize, what: &str) -> Read<Column<'a, T>> {
        let found = self.count(T::SIZE)?;
        if found != n {
            return Err(format!("{what}: {found} values for {n}"));
        }
        let bytes = self.take(n * T::SIZE)?;
        self.skip_pad()?;
        Ok(Column(bytes, std::marker::PhantomData))
    }

    /// A vector of numbers that must have `n` of them; `what` names it in
    /// the error.
    pub(crate) fn vec_of<T: Le>(&mut self, n: usize, what: &str) -> Read<Vec<T>> {
        let v = self.vec()?;
        if v.len() != n {
            return Err(format!("{what}: {} values for {n}", v.len()));
        }
        Ok(v)
    }

    pub(crate) fn bools(&mut self, n: usize, what: &str) -> Read<Vec<bool>> {
        let v: Vec<u8> = self.vec_of(n, what)?;
        if v.iter().any(|&b| b > 1) {
            return Err(format!("{what}: a flag that is neither 0 nor 1"));
        }
        Ok(v.into_iter().map(|b| b != 0).collect())
    }

    /// The offsets of `n` lists that together hold `total` items (see
    /// [`Sink::offsets`]): `n + 1` numbers from 0 to `total`, never
    /// decreasing.
    pub(crate) fn offsets(&mut self, n: usize, what: &str) -> Read<Offsets> {
        let v: Vec<u64> = self.vec()?;
        // (`n` may be any number, the last of other offsets)
        if n.checked_add(1) != Some(v.len()) {
            return Err(format!(
                "{what}: offsets of {} lists for {n}",
                v.len().max(1) - 1
            ));
        }
        if v[0] != 0 || v.windows(2).any(|w| w[0] > w[1]) {
            return Err(format!("{what}: offsets out of order"));
        }
        if usize::try_from(v[n]).is_err() {
            return Err(truncated());
        }
        Ok(Offsets(v))
    }

    /// The offsets of lists whose number is whatever the file says.
    pub(crate) fn offsets_any(&mut self, what: &str) -> Read<Offsets> {
        let v: Vec<u64> = self.vec()?;
        if v.is_empty() {
            return Err(format!("{what}: no offsets"));
        }
        if !in_order(&v) {
            return Err(format!("{what}: offsets out of order"));
        }
        if usize::try_from(v[v.len() - 1]).is_err() {
            return Err(truncated());
        }
        Ok(Offsets(v))
    }

    /// `n` texts.
    pub(crate) fn strings(&mut self, n: usize, what: &str) -> Read<Vec<String>> {
        let off = self.offsets(n, what)?;
        self.strings_at(&off, what)
    }

    /// Texts, as many as the file says.
    pub(crate) fn strings_any(&mut self, what: &str) -> Read<Vec<String>> {
        let off = self.offsets_any(what)?;
        self.strings_at(&off, what)
    }

    fn strings_at(&mut self, off: &Offsets, what: &str) -> Read<Vec<String>> {
        let total = self.count(1)?;
        if total != off.total() {
            return Err(format!("{what}: {total} bytes of text for {}", off.total()));
        }
        let bytes = self.take(total)?;
        self.skip_pad()?;
        let text = text_of(&off.0, bytes, what)?;
        Ok((0..off.n())
            .map(|i| text[off.range(i)].to_string())
            .collect())
    }

    pub(crate) fn opt_strings(&mut self, n: usize, what: &str) -> Read<Vec<Option<String>>> {
        let there = self.bools(n, what)?;
        let texts = self.strings(n, what)?;
        there
            .into_iter()
            .zip(texts)
            .map(|(there, t)| match (there, t.is_empty()) {
                (true, _) => Ok(Some(t)),
                (false, true) => Ok(None),
                (false, false) => Err(format!("{what}: a text for an absent value")),
            })
            .collect()
    }

    /// Texts that may be absent, as many as the file says.
    pub(crate) fn opt_strings_any(&mut self, what: &str) -> Read<Vec<Option<String>>> {
        let there: Vec<u8> = self.vec()?;
        let n = there.len();
        // back to the flags, now that their number is known
        self.pos -= (8 + n).next_multiple_of(8);
        self.opt_strings(n, what)
    }
}

/// Whether offsets start at 0 and never decrease.
fn in_order(offsets: &[u64]) -> bool {
    offsets[0] == 0 && offsets.windows(2).all(|w| w[0] <= w[1])
}

/// The text that `bytes` are, unless it is not UTF-8 or some of `offsets`,
/// which are in order and end with it, cuts a character.
fn text_of<'t>(offsets: &[u64], bytes: &'t [u8], what: &str) -> Read<&'t str> {
    // one check of the whole text, then of each cut
    let text = std::str::from_utf8(bytes).map_err(|_| format!("{what}: text that is not UTF-8"))?;
    match offsets.iter().all(|&at| text.is_char_boundary(at as usize)) {
        true => Ok(text),
        false => Err(format!("{what}: text cut inside a character")),
    }
}

/// An error unless `offsets`, one at least, cut `bytes` into texts, as
/// [`Sink::strings`] writes them.
pub(crate) fn check_texts(offsets: &[u64], bytes: &[u8], what: &str) -> Read<()> {
    if !in_order(offsets) {
        return Err(format!("{what}: offsets out of order"));
    }
    let total = offsets[offsets.len() - 1];
    if total != bytes.len() as u64 {
        return Err(format!("{what}: {} bytes of text for {total}", bytes.len()));
    }
    text_of(offsets, bytes, what).map(|_| ())
}

/// A table of numbers in the bytes of its section.
pub(crate) struct Column<'a, T>(&'a [u8], std::marker::PhantomData<T>);

impl<'a, T: Le + 'a> Column<'a, T> {
    /// The values of `range` (which is within the table).
    pub(crate) fn slice(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = T> + 'a {
        self.0[range.start * T::SIZE..range.end * T::SIZE]
            .chunks_exact(T::SIZE)
            .map(T::get)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = T> + 'a {
        self.0.chunks_exact(T::SIZE).map(T::get)
    }
}

/// Checked offsets of lists laid end to end.
pub(crate) struct Offsets(Vec<u64>);

impl Offsets {
    /// Number of lists.
    pub(crate) fn n(&self) -> usize {
        self.0.len() - 1
    }

    /// Items in all the lists.
    pub(crate) fn total(&self) -> usize {
        self.0[self.0.len() - 1] as usize
    }

    /// The items of list `i`.
    pub(crate) fn range(&self, i: usize) -> std::ops::Range<usize> {
        self.0[i] as usize..self.0[i + 1] as usize
    }
}

/// An error unless every value of `v` is below `bound`.
pub(crate) fn all_below(v: &[u32], bound: usize, what: &str) -> Read<()> {
    match v.iter().find(|&&x| x as usize >= bound) {
        None => Ok(()),
        Some(x) => Err(format!("{what}: index {x} of {bound}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_come_back_as_written() {
        let mut s = Sink::default();
        s.vec(&[1i32, -2, 3]);
        s.vec(&[0.5f32]);
        s.vec::<i64>(&[]);
        s.strings(3, ["a", "", "çã"].into_iter());
        s.opt_strings(2, [None, Some("")].into_iter());
        s.bool(true);
        s.offsets(2, [3usize, 0].into_iter());
        let bytes = s.into_bytes();
        assert_eq!(bytes.len() % 8, 0);
        let mut r = Source::new(&bytes);
        assert_eq!(r.vec::<i32>().unwrap(), [1, -2, 3]);
        assert_eq!(r.vec::<f32>().unwrap(), [0.5]);
        assert!(r.vec::<i64>().unwrap().is_empty());
        assert_eq!(r.strings(3, "t").unwrap(), ["a", "", "çã"]);
        assert_eq!(r.opt_strings(2, "t").unwrap(), [None, Some(String::new())]);
        assert!(r.bool().unwrap());
        let off = r.offsets(2, "o").unwrap();
        assert_eq!((off.range(0), off.range(1)), (0..3, 3..3));
        r.end().unwrap();
    }

    #[test]
    fn a_length_beyond_the_bytes_left_is_an_error() {
        let mut s = Sink::default();
        s.u64(u64::MAX / 2);
        s.u64(0);
        let bytes = s.into_bytes();
        assert!(Source::new(&bytes).vec::<u64>().is_err());
        assert!(Source::new(&bytes).vec::<u8>().is_err());
        assert!(Source::new(&bytes).strings_any("t").is_err());
        assert!(Source::new(&bytes[..4]).u64().is_err());
    }

    fn sum(kind: fn() -> Checksum, b: &[u8]) -> u64 {
        let mut c = kind();
        c.update(b);
        c.value()
    }

    #[test]
    fn the_checksum_tells_words_apart() {
        let a = [0u8; 16];
        let mut b = a;
        b[15] = 0x80;
        for kind in [Checksum::plain, Checksum::mixed] {
            assert_ne!(sum(kind, &a), sum(kind, &b));
            assert_ne!(sum(kind, &a), sum(kind, &a[..8]));
            // in one go or in parts
            let mut parts = kind();
            parts.update(&b[..8]);
            parts.update(&b[8..]);
            assert_eq!(parts.value(), sum(kind, &b));
        }
    }

    /// Every two bits of a few words, those of one word and of two: the sum
    /// of the first formats misses some, the other none.
    #[test]
    fn two_changed_bits_never_cancel_out() {
        let words = 12;
        let mut rng = crate::street::link::tests::Rng(41);
        let mut data: Vec<u8> = (0..words).flat_map(|_| rng.next().to_le_bytes()).collect();
        let flip = |data: &mut [u8], bit: usize| data[bit / 8] ^= 1 << (bit % 8);
        let mut missed = [0, 0];
        for (kind, missed) in [Checksum::plain, Checksum::mixed]
            .into_iter()
            .zip(&mut missed)
        {
            let right = sum(kind, &data);
            for a in 0..64 * words {
                flip(&mut data, a);
                assert_ne!(sum(kind, &data), right, "bit {a}");
                for b in 0..a {
                    flip(&mut data, b);
                    *missed += usize::from(sum(kind, &data) == right);
                    flip(&mut data, b);
                }
                flip(&mut data, a);
            }
        }
        assert!(missed[0] >= words * (words - 1) / 2, "{missed:?}");
        assert_eq!(missed[1], 0);
    }

    /// In neighbouring words, whatever the data: a bit changes the sum of a
    /// word and the state by plus or minus one number, and so the state
    /// after the rotation by one of four, the carries out of its two parts.
    /// None, multiplied, is what a bit of the next word takes back.
    #[test]
    fn no_data_lets_two_bits_of_neighbouring_words_cancel_out() {
        let by_bit = |i: u32| (1u64 << i).wrapping_mul(ROUND[0]);
        let signed = |x: u64| [x, x.wrapping_neg()];
        let all: std::collections::HashSet<u64> = (0..64).flat_map(|i| signed(by_bit(i))).collect();
        for d in (0..64).flat_map(|i| signed(by_bit(i))) {
            for carries in [
                0,
                1,
                (1u64 << 31).wrapping_neg(),
                1u64.wrapping_sub(1 << 31),
            ] {
                let after = d.rotate_left(31).wrapping_add(carries);
                assert!(!all.contains(&after.wrapping_mul(ROUND[1])));
            }
        }
    }
}

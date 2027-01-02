//! Minimal protocol-buffers wire-format reader, enough for the OSM PBF
//! messages. Only the wire types used there are supported; anything else is
//! reported as an error rather than guessed at.

use std::fmt;

/// A malformed or unsupported protobuf message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError(pub String);

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DecodeError {}

pub type Result<T> = std::result::Result<T, DecodeError>;

fn err<T>(msg: &str) -> Result<T> {
    Err(DecodeError(msg.to_string()))
}

/// The value of one field, as found on the wire.
#[derive(Debug, Clone, Copy)]
pub enum Value<'a> {
    Varint(u64),
    Fixed64,
    Bytes(&'a [u8]),
    Fixed32,
}

impl<'a> Value<'a> {
    pub fn as_u64(self) -> Result<u64> {
        match self {
            Value::Varint(v) => Ok(v),
            _ => err("expected a varint field"),
        }
    }

    pub fn as_i64(self) -> Result<i64> {
        self.as_u64().map(|v| v as i64)
    }

    pub fn as_sint64(self) -> Result<i64> {
        self.as_u64().map(zigzag)
    }

    pub fn as_bytes(self) -> Result<&'a [u8]> {
        match self {
            Value::Bytes(b) => Ok(b),
            _ => err("expected a length-delimited field"),
        }
    }
}

/// Decode a zigzag-encoded signed integer.
#[inline]
pub fn zigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

/// The numbers that fields may have.
const FIELDS: std::ops::Range<u32> = 1..1 << 29;

/// Iterator over the `(field number, value)` pairs of one message.
pub struct Fields<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Fields<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Fields { buf, pos: 0 }
    }

    fn varint(&mut self) -> Result<u64> {
        read_varint(self.buf, &mut self.pos)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.buf.len());
        match end {
            Some(end) => {
                let out = &self.buf[self.pos..end];
                self.pos = end;
                Ok(out)
            }
            None => err("field runs past the end of the message"),
        }
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<(u32, Value<'a>)>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.buf.len() {
            return None;
        }
        Some((|| {
            let key = self.varint()?;
            let Some(field) = u32::try_from(key >> 3).ok().filter(|f| FIELDS.contains(f)) else {
                return err(&format!("no field has the number {}", key >> 3));
            };
            let value = match key & 7 {
                0 => Value::Varint(self.varint()?),
                1 => {
                    self.take(8)?;
                    Value::Fixed64
                }
                2 => {
                    // (more than memory can hold is more than there is)
                    let len = usize::try_from(self.varint()?).unwrap_or(usize::MAX);
                    Value::Bytes(self.take(len)?)
                }
                5 => {
                    self.take(4)?;
                    Value::Fixed32
                }
                w => return err(&format!("unsupported wire type {w}")),
            };
            Ok((field, value))
        })())
    }
}

/// Read one base-128 varint at `*pos`, advancing it: an error when it has
/// more than 64 bits, of which the tenth byte has one.
#[inline]
pub fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64> {
    let mut out = 0u64;
    let mut shift = 0u32;
    loop {
        let Some(&b) = buf.get(*pos) else {
            return err("truncated varint");
        };
        *pos += 1;
        if shift >= 63 && (shift > 63 || b > 1) {
            return err("varint longer than 64 bits");
        }
        out |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Ok(out);
        }
        shift += 7;
    }
}

/// Iterator over a packed repeated varint field.
pub struct Packed<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Packed<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Packed { buf, pos: 0 }
    }
}

impl Iterator for Packed<'_> {
    type Item = Result<u64>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.buf.len() {
            None
        } else {
            Some(read_varint(self.buf, &mut self.pos))
        }
    }
}

/// Put the values that a field of a repeated `uint32`, `int32` or `uint64`
/// has after those of the ones before it in the message: a writer may pack
/// them in one field, as all do, in several, or give each its own.
pub fn extend_u64(values: &mut Vec<u64>, field: Value) -> Result<()> {
    if let Value::Varint(v) = field {
        values.push(v);
        return Ok(());
    }
    for v in Packed::new(field.as_bytes()?) {
        values.push(v?);
    }
    Ok(())
}

/// [`extend_u64`] of a repeated `sint64` that is delta-coded, whose running
/// sums the values are: they go on from one field to the next.
pub fn extend_delta_sint64(values: &mut Vec<i64>, field: Value) -> Result<()> {
    let mut sum = values.last().copied().unwrap_or(0);
    if let Value::Varint(v) = field {
        values.push(sum.wrapping_add(zigzag(v)));
        return Ok(());
    }
    for v in Packed::new(field.as_bytes()?) {
        sum = sum.wrapping_add(zigzag(v?));
        values.push(sum);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod encode {
    //! A tiny encoder used by the tests to build PBF files by hand.

    pub fn varint(out: &mut Vec<u8>, mut v: u64) {
        while v >= 0x80 {
            out.push((v as u8) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }

    pub fn zz(v: i64) -> u64 {
        ((v << 1) ^ (v >> 63)) as u64
    }

    pub fn field_varint(out: &mut Vec<u8>, field: u32, v: u64) {
        varint(out, u64::from(field) << 3);
        varint(out, v);
    }

    pub fn field_bytes(out: &mut Vec<u8>, field: u32, b: &[u8]) {
        varint(out, (u64::from(field) << 3) | 2);
        varint(out, b.len() as u64);
        out.extend_from_slice(b);
    }

    pub fn packed(values: impl IntoIterator<Item = u64>) -> Vec<u8> {
        let mut out = Vec::new();
        for v in values {
            varint(&mut out, v);
        }
        out
    }

    pub fn packed_delta(values: &[i64]) -> Vec<u8> {
        let mut prev = 0i64;
        packed(values.iter().map(|&v| {
            let d = v - prev;
            prev = v;
            zz(d)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::encode::*;
    use super::*;

    #[test]
    fn varints_and_zigzag_roundtrip() {
        for v in [0u64, 1, 127, 128, 300, u64::from(u32::MAX), u64::MAX] {
            let mut b = Vec::new();
            varint(&mut b, v);
            let mut pos = 0;
            assert_eq!(read_varint(&b, &mut pos).unwrap(), v);
            assert_eq!(pos, b.len());
        }
        for v in [0i64, -1, 1, -64, 64, i64::MIN, i64::MAX] {
            assert_eq!(zigzag(zz(v)), v);
        }
    }

    #[test]
    fn delta_coded_packed_field() {
        let ids = [10i64, 12, 11, -5, 1_000_000_000_000];
        let mut read = Vec::new();
        extend_delta_sint64(&mut read, Value::Bytes(&packed_delta(&ids))).unwrap();
        assert_eq!(read, ids);
    }

    /// Bits past the 64th, and field numbers there are none of, are not
    /// cut off to make others.
    #[test]
    fn numbers_too_large_are_an_error() {
        let nine = [0x80u8; 9];
        let ends = |last: &[u8]| read_varint(&[&nine[..], last].concat(), &mut 0);
        assert_eq!((ends(&[0]), ends(&[1])), (Ok(0), Ok(1 << 63)));
        for last in [&[2][..], &[0x7f], &[0x80, 0], &[0x81, 0]] {
            assert_eq!(ends(last).unwrap_err().0, "varint longer than 64 bits");
        }
        for field in [0, 1 << 29, (1 << 32) + 1] {
            let mut b = Vec::new();
            varint(&mut b, field << 3);
            varint(&mut b, 7);
            let e = Fields::new(&b).next().unwrap().unwrap_err();
            assert_eq!(e.0, format!("no field has the number {field}"));
        }
        let mut b = Vec::new();
        varint(&mut b, 1 << 3 | 2);
        varint(&mut b, (1 << 32) + 1);
        b.push(7);
        assert!(Fields::new(&b).next().unwrap().is_err());
    }

    #[test]
    fn truncated_input_is_an_error() {
        let mut b = Vec::new();
        field_bytes(&mut b, 1, b"hello");
        b.truncate(4);
        assert!(Fields::new(&b).next().unwrap().is_err());
    }
}

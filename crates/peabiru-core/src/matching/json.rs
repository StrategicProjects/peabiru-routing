//! A small reader of JSON for the files of traces. It goes over the text
//! once and keeps nothing: the caller says what to do with each member of an
//! object and each element of an array, or skips them. Anything that is not
//! JSON (RFC 8259) and values more than [`DEEPEST`] deep are errors. The
//! time it takes grows with the length of the text alone.

use super::xml::{bad, Bad, DEEPEST};
use std::borrow::Cow;

pub(super) struct Reader<'a> {
    text: &'a str,
    /// The next byte to read.
    next: usize,
    /// The objects and arrays open.
    depth: usize,
}

/// What a value is, by its first byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Object,
    Array,
    String,
    Number,
    True,
    False,
    Null,
}

fn not_json<T>(at: usize, why: &str) -> Result<T, Bad> {
    bad(at, format!("not JSON: {why}"))
}

impl<'a> Reader<'a> {
    /// A reader from the byte `next` of the text on.
    pub(super) fn new(text: &'a str, next: usize) -> Reader<'a> {
        Reader {
            text,
            next,
            depth: 0,
        }
    }

    fn byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.next).copied()
    }

    fn spaces(&mut self) {
        while let Some(b' ' | b'\t' | b'\r' | b'\n') = self.byte() {
            self.next += 1;
        }
    }

    /// The kind of the next value and the byte it starts at.
    pub(super) fn peek(&mut self) -> Result<(Kind, usize), Bad> {
        self.spaces();
        let kind = match self.byte() {
            Some(b'{') => Kind::Object,
            Some(b'[') => Kind::Array,
            Some(b'"') => Kind::String,
            Some(b'-' | b'0'..=b'9') => Kind::Number,
            Some(b't') => Kind::True,
            Some(b'f') => Kind::False,
            Some(b'n') => Kind::Null,
            Some(_) => return not_json(self.next, "a value is expected"),
            None => return not_json(self.next, "the text ends where a value is expected"),
        };
        Ok((kind, self.next))
    }

    /// Nothing but blanks is left.
    pub(super) fn end(&mut self) -> Result<(), Bad> {
        self.spaces();
        match self.byte() {
            Some(_) => not_json(self.next, "there is more text after the document"),
            None => Ok(()),
        }
    }

    /// Go into an object or an array, past its first byte; whether it has
    /// something inside.
    fn open(&mut self, close: u8) -> Result<bool, Bad> {
        if self.depth >= DEEPEST {
            let why = format!("a value is inside {DEEPEST} others, which is too deep");
            return bad(self.next, why);
        }
        self.next += 1;
        self.spaces();
        if self.byte() == Some(close) {
            self.next += 1;
            return Ok(false);
        }
        self.depth += 1;
        Ok(true)
    }

    /// Past the comma after an element, or out of what has it; whether there
    /// is another one.
    fn more(&mut self, close: u8) -> Result<bool, Bad> {
        self.spaces();
        match self.byte() {
            Some(b',') => {
                self.next += 1;
                self.spaces();
                Ok(true)
            }
            Some(b) if b == close => {
                self.next += 1;
                self.depth -= 1;
                Ok(false)
            }
            Some(_) => not_json(self.next, "a comma or the end of a list is expected"),
            None => not_json(self.next, "the text ends inside an object or an array"),
        }
    }

    /// Read an object, which is the next value: `each` is given the name of
    /// each member and the byte this starts at, and has to read its value.
    pub(super) fn object(
        &mut self,
        mut each: impl FnMut(&mut Self, &str, usize) -> Result<(), Bad>,
    ) -> Result<(), Bad> {
        let mut more = self.open(b'}')?;
        while more {
            let at = self.next;
            if self.byte() != Some(b'"') {
                return not_json(at, "the name of a member is expected");
            }
            let name = self.string()?;
            self.spaces();
            if self.byte() != Some(b':') {
                return not_json(self.next, "a colon is expected");
            }
            self.next += 1;
            each(self, &name, at)?;
            more = self.more(b'}')?;
        }
        Ok(())
    }

    /// Read an array, which is the next value: `each` has to read each of
    /// its elements.
    pub(super) fn array(
        &mut self,
        mut each: impl FnMut(&mut Self) -> Result<(), Bad>,
    ) -> Result<(), Bad> {
        let mut more = self.open(b']')?;
        while more {
            each(self)?;
            more = self.more(b']')?;
        }
        Ok(())
    }

    /// Read a value of any kind and leave it.
    pub(super) fn skip(&mut self) -> Result<(), Bad> {
        match self.peek()?.0 {
            Kind::Object => self.object(|r, _, _| r.skip()),
            Kind::Array => self.array(|r| r.skip()),
            Kind::String => self.string().map(|_| ()),
            Kind::Number => self.number().map(|_| ()),
            Kind::True => self.word("true"),
            Kind::False => self.word("false"),
            Kind::Null => self.word("null"),
        }
    }

    fn word(&mut self, word: &str) -> Result<(), Bad> {
        if !self.text[self.next..].starts_with(word) {
            return not_json(self.next, "a value is expected");
        }
        self.next += word.len();
        Ok(())
    }

    fn digits(&mut self) -> Result<(), Bad> {
        let start = self.next;
        while let Some(b'0'..=b'9') = self.byte() {
            self.next += 1;
        }
        if self.next == start {
            return not_json(start, "a digit is expected");
        }
        Ok(())
    }

    /// Read a number, which is the next value, as it is written: what
    /// `str::parse::<f64>` takes.
    pub(super) fn number(&mut self) -> Result<&'a str, Bad> {
        let start = self.next;
        if self.byte() == Some(b'-') {
            self.next += 1;
        }
        if self.byte() == Some(b'0') {
            self.next += 1;
            if let Some(b'0'..=b'9') = self.byte() {
                return not_json(start, "a number starts with 0");
            }
        } else {
            self.digits()?;
        }
        if self.byte() == Some(b'.') {
            self.next += 1;
            self.digits()?;
        }
        if let Some(b'e' | b'E') = self.byte() {
            self.next += 1;
            if let Some(b'+' | b'-') = self.byte() {
                self.next += 1;
            }
            self.digits()?;
        }
        Ok(&self.text[start..self.next])
    }

    /// Read a string, which is the next value.
    pub(super) fn string(&mut self) -> Result<Cow<'a, str>, Bad> {
        let start = self.next;
        self.next += 1;
        // what is before an escape, and the text since the last one
        let mut out = String::new();
        let mut from = self.next;
        loop {
            match self.byte() {
                Some(b'"') => {
                    let rest = &self.text[from..self.next];
                    self.next += 1;
                    if out.is_empty() {
                        return Ok(Cow::Borrowed(rest));
                    }
                    out.push_str(rest);
                    return Ok(Cow::Owned(out));
                }
                Some(b'\\') => {
                    out.push_str(&self.text[from..self.next]);
                    out.push(self.escape()?);
                    from = self.next;
                }
                Some(0..=0x1f) => {
                    return not_json(self.next, "a control character inside a string");
                }
                Some(_) => self.next += 1,
                None => return not_json(start, "a string has no end"),
            }
        }
    }

    /// The character of an escape, from its backslash on.
    fn escape(&mut self) -> Result<char, Bad> {
        let at = self.next;
        self.next += 2;
        Ok(match self.text.as_bytes().get(at + 1) {
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
                let first = self.unit(at)?;
                // the two halves of a character above U+FFFF
                let mut units = [first, 0];
                if (0xd800..0xdc00).contains(&first) {
                    if !self.text.as_bytes()[self.next..].starts_with(b"\\u") {
                        return not_json(at, "half of a character");
                    }
                    self.next += 2;
                    units[1] = self.unit(at)?;
                }
                match char::decode_utf16(units).next() {
                    Some(Ok(c)) => c,
                    _ => return not_json(at, "half of a character"),
                }
            }
            _ => return not_json(at, "an escape of no known kind"),
        })
    }

    /// The four hexadecimal digits of an escape that starts at `at`.
    fn unit(&mut self, at: usize) -> Result<u16, Bad> {
        let mut unit = 0;
        for _ in 0..4 {
            let digit = self.byte().and_then(|b| char::from(b).to_digit(16));
            let Some(digit) = digit else {
                return not_json(at, "an escape without four hexadecimal digits");
            };
            unit = unit << 4 | digit as u16;
            self.next += 1;
        }
        Ok(unit)
    }
}

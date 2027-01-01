//! A small reader of XML for the files of traces: elements and their
//! attributes, text, comments, CDATA sections, processing instructions, the
//! five entities of XML and the numbered ones. A document type declaration,
//! anything that is not well formed and elements more than [`DEEPEST`]
//! deep are errors. The time it takes grows with the length of the text
//! alone.

use std::borrow::Cow;

/// The most elements open at once.
pub(super) const DEEPEST: usize = 256;

/// Why a text cannot be read, and the byte it is at, from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bad {
    pub(super) at: usize,
    pub(super) why: String,
}

/// An error at a byte.
pub(super) fn bad<T>(at: usize, why: impl Into<String>) -> Result<T, Bad> {
    Err(Bad {
        at,
        why: why.into(),
    })
}

/// The start of a text of the file, to say what was found. A NUL, which JSON
/// may have, is written as JSON has it.
pub(super) fn shown(text: &str) -> Cow<'_, str> {
    let text = match text.char_indices().nth(40) {
        Some((end, _)) => Cow::Owned(format!("{}...", &text[..end])),
        None => Cow::Borrowed(text),
    };
    if text.contains('\0') {
        return Cow::Owned(text.replace('\0', "\\u0000"));
    }
    text
}

/// A piece of a document. The names of the elements are without their
/// prefix, those of the attributes as they are.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Piece<'a> {
    Start {
        name: &'a str,
        attributes: Vec<(&'a str, Cow<'a, str>)>,
    },
    /// The end of the element opened last; an empty one (`<a/>`) has it too.
    End,
    /// A run of text. What an element says may come in several.
    Text(Cow<'a, str>),
}

pub(super) struct Reader<'a> {
    text: &'a str,
    /// The next byte to read, and the first of the last piece.
    next: usize,
    pub(super) at: usize,
    /// The elements open, by their whole names.
    open: Vec<&'a str>,
    /// The element opened last was an empty one: its end is to be told.
    empty: bool,
    root: bool,
}

/// A name without its prefix.
fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |n| n.1)
}

impl<'a> Reader<'a> {
    pub(super) fn new(text: &'a str) -> Reader<'a> {
        Reader {
            text,
            next: 0,
            at: 0,
            open: Vec::new(),
            empty: false,
            root: false,
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.next..]
    }

    /// Move past `end`, and give what is before it.
    fn until(&mut self, end: &str, what: &str) -> Result<&'a str, Bad> {
        let rest = self.rest();
        let Some(n) = rest.find(end) else {
            return bad(self.at, format!("{what} has no end"));
        };
        self.next += n + end.len();
        Ok(&rest[..n])
    }

    fn spaces(&mut self) -> bool {
        let rest = self.rest();
        let n = rest.len() - rest.trim_start_matches([' ', '\t', '\r', '\n']).len();
        self.next += n;
        n > 0
    }

    fn name(&mut self) -> Result<&'a str, Bad> {
        let rest = self.rest();
        let ends = |c: char| c.is_ascii_whitespace() || "/>=<\"'&".contains(c);
        let name = &rest[..rest.find(ends).unwrap_or(rest.len())];
        let first = name.chars().next();
        if !first.is_some_and(|c| c.is_alphabetic() || c == '_' || c == ':') {
            return bad(self.next, "a name is expected");
        }
        self.next += name.len();
        Ok(name)
    }

    /// The next piece, `None` at the end of the document.
    pub(super) fn piece(&mut self) -> Result<Option<Piece<'a>>, Bad> {
        if std::mem::take(&mut self.empty) {
            self.open.pop();
            return Ok(Some(Piece::End));
        }
        loop {
            self.at = self.next;
            let rest = self.rest();
            if rest.is_empty() {
                return match self.open.last() {
                    Some(name) => bad(self.at, format!("the file ends inside <{}>", shown(name))),
                    None if !self.root => bad(self.at, "there is no element"),
                    None => Ok(None),
                };
            }
            if !rest.starts_with('<') {
                let text = &rest[..rest.find('<').unwrap_or(rest.len())];
                self.next += text.len();
                if self.open.is_empty() {
                    let blank = text.trim_matches([' ', '\t', '\r', '\n']);
                    if !blank.is_empty() {
                        return bad(self.at, "text outside of the elements");
                    }
                    continue;
                }
                return Ok(Some(Piece::Text(plain(text, self.at)?)));
            }
            if rest.starts_with("<!--") {
                self.next += 4;
                self.until("-->", "a comment")?;
            } else if rest.starts_with("<![CDATA[") && !self.open.is_empty() {
                self.next += 9;
                let text = self.until("]]>", "a CDATA section")?;
                self.at += 9;
                return Ok(Some(Piece::Text(Cow::Borrowed(text))));
            } else if rest.starts_with("<?") {
                self.until("?>", "an instruction")?;
            } else if rest.starts_with("<!") {
                return bad(self.at, "a declaration (<!...>), which is not supported");
            } else if rest.starts_with("</") {
                self.next += 2;
                let name = self.name()?;
                self.spaces();
                if !self.rest().starts_with('>') {
                    return bad(self.next, format!("</{}> has no end", shown(name)));
                }
                self.next += 1;
                return match self.open.pop() {
                    Some(open) if open == name => Ok(Some(Piece::End)),
                    Some(open) => bad(
                        self.at,
                        format!("</{}> closes <{}>", shown(name), shown(open)),
                    ),
                    None => bad(self.at, format!("</{}> closes nothing", shown(name))),
                };
            } else {
                return self.start().map(Some);
            }
        }
    }

    /// The start of an element.
    fn start(&mut self) -> Result<Piece<'a>, Bad> {
        self.next += 1;
        let name = self.name()?;
        if self.open.is_empty() && self.root {
            return bad(
                self.at,
                format!("<{}> after the end of the document", shown(name)),
            );
        }
        if self.open.len() >= DEEPEST {
            let why = format!(
                "<{}> is inside {DEEPEST} others, which is too deep",
                shown(name)
            );
            return bad(self.at, why);
        }
        self.root = true;
        let mut attributes: Vec<(&'a str, Cow<'a, str>)> = Vec::new();
        loop {
            let apart = self.spaces();
            let rest = self.rest();
            if rest.starts_with('>') {
                self.next += 1;
                break;
            }
            if rest.starts_with("/>") {
                self.next += 2;
                self.empty = true;
                break;
            }
            if rest.is_empty() || !apart {
                return bad(self.at, format!("<{}> is not well formed", shown(name)));
            }
            let key = self.name()?;
            self.spaces();
            if !self.rest().starts_with('=') {
                return bad(
                    self.next,
                    format!("the attribute {} has no value", shown(key)),
                );
            }
            self.next += 1;
            self.spaces();
            let quote = match self.rest().chars().next() {
                Some('"') => "\"",
                Some('\'') => "'",
                _ => {
                    return bad(
                        self.next,
                        format!("the value of {} is not in quotes", shown(key)),
                    )
                }
            };
            self.next += 1;
            let at = self.next;
            let value = self.until(quote, "the value of an attribute")?;
            if value.contains('<') {
                return bad(at, format!("the value of {} has a <", shown(key)));
            }
            attributes.push((key, plain(value, at)?));
        }
        if let Some(key) = twice(&attributes) {
            let why = format!("<{}> has the attribute {} twice", shown(name), shown(key));
            return bad(self.at, why);
        }
        self.open.push(name);
        Ok(Piece::Start {
            name: local(name),
            attributes,
        })
    }
}

/// A name that two of the attributes have.
fn twice<'a>(attributes: &[(&'a str, Cow<'a, str>)]) -> Option<&'a str> {
    if attributes.len() < 2 {
        return None;
    }
    let mut keys: Vec<&str> = attributes.iter().map(|a| a.0).collect();
    keys.sort_unstable();
    keys.windows(2).find(|w| w[0] == w[1]).map(|w| w[0])
}

/// A text with its entities replaced; it starts at byte `at`.
fn plain(text: &str, at: usize) -> Result<Cow<'_, str>, Bad> {
    if !text.contains('&') {
        return Ok(Cow::Borrowed(text));
    }
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    while let Some(n) = text[done..].find('&') {
        out.push_str(&text[done..done + n]);
        let start = done + n;
        let unknown = || Bad {
            at: at + start,
            why: "an entity other than &amp; &lt; &gt; &quot; &apos; and the numbered ones".into(),
        };
        let rest = &text[start + 1..];
        let name = &rest[..rest.find(';').ok_or_else(unknown)?];
        let c = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = name.strip_prefix('#').ok_or_else(unknown)?;
                let (digits, base) = match number.strip_prefix('x') {
                    Some(hex) => (hex, 16),
                    None => (number, 10),
                };
                let plus = digits.starts_with('+');
                let code = u32::from_str_radix(digits, base).ok().filter(|_| !plus);
                let allowed = |c: &char| !c.is_control() || "\t\n\r".contains(*c);
                let c = code.and_then(char::from_u32).filter(allowed);
                c.ok_or_else(unknown)?
            }
        };
        out.push(c);
        done = start + name.len() + 2;
    }
    out.push_str(&text[done..]);
    Ok(Cow::Owned(out))
}

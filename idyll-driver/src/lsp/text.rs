//! Places in a file as the protocol says them, and files as it names them.
//!
//! The compiler counts in bytes of UTF-8; the protocol in lines and, by
//! default, UTF-16 code units along a line (or, where the editor says it can,
//! bytes: see [`Encoding`]). A file is named by a `file:` URI.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// How a column is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf-8",
            Encoding::Utf16 => "utf-16",
        }
    }
}

/// A text, with where each of its lines starts.
pub struct Lines<'t> {
    text: &'t str,
    starts: Vec<usize>,
    encoding: Encoding,
}

impl<'t> Lines<'t> {
    pub fn new(text: &'t str, encoding: Encoding) -> Lines<'t> {
        // (a line ends at `\n`, `\r\n` or a `\r` alone, as the protocol
        // says, and as the compiler reads them)
        let mut starts = vec![0];
        let bytes = text.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' || (b == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
                starts.push(i + 1);
            }
        }
        Lines { text, starts, encoding }
    }

    /// The byte `at` (clamped into the text, and back to a character's
    /// start) as a position: `{line, character}`.
    pub fn position(&self, at: usize) -> Value {
        let (line, character) = self.line_col(at);
        json!({ "line": line, "character": character })
    }

    pub fn line_col(&self, at: usize) -> (usize, usize) {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        let line = self.starts.partition_point(|&s| s <= at) - 1;
        let start = self.starts[line];
        let character = match self.encoding {
            Encoding::Utf8 => at - start,
            Encoding::Utf16 => self.text[start..at].encode_utf16().count(),
        };
        (line, character)
    }

    /// The bytes `span` as a range: `{start, end}`.
    pub fn range(&self, (s, e): (usize, usize)) -> Value {
        json!({ "start": self.position(s), "end": self.position(e) })
    }

    /// The byte a position is at: past the end of its line is the line's
    /// end, past the last line the text's end.
    pub fn offset(&self, line: usize, character: usize) -> usize {
        let Some(&start) = self.starts.get(line) else { return self.text.len() };
        let end = self.starts.get(line + 1).map_or(self.text.len(), |&n| n);
        let row = &self.text[start..end];
        let row = row.strip_suffix('\n').unwrap_or(row);
        let row = row.strip_suffix('\r').unwrap_or(row);
        match self.encoding {
            Encoding::Utf8 => {
                let mut at = character.min(row.len());
                while !row.is_char_boundary(at) {
                    at -= 1;
                }
                start + at
            }
            Encoding::Utf16 => {
                let mut units = 0;
                for (i, c) in row.char_indices() {
                    if units >= character {
                        return start + i;
                    }
                    units += c.len_utf16();
                }
                start + row.len()
            }
        }
    }

    /// The byte a protocol position (`{line, character}`) is at.
    pub fn offset_of(&self, position: &Value) -> usize {
        let n = |k: &str| position.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
        self.offset(n("line"), n("character"))
    }
}

/// The file a `file:` URI names, if it names one.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // (`file:///c%3A/x` on Windows, and a share there, `file://host/share`)
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return cfg!(windows).then(|| percent_decode(rest)).flatten().map(|share| PathBuf::from(format!(r"\\{}", share.replace('/', "\\"))));
    }
    let decoded = percent_decode(rest)?;
    if cfg!(windows) {
        let bytes = decoded.as_bytes();
        // `/C:/x` is `C:/x`
        if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
            return Some(PathBuf::from(decoded[1..].replace('/', "\\")));
        }
    }
    Some(PathBuf::from(decoded))
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The `file:` URI of a path, as an editor writes one.
pub fn uri_of(path: &Path) -> String {
    // (without the `\\?\` canonicalising puts on Windows, which no editor
    // opens; a share, `\\server\share`, is the URI's host)
    let plain = crate::workspace::plain_path(&path.display().to_string());
    let shown = plain.replace('\\', "/");
    let mut out = String::from("file://");
    let shown = match plain.strip_prefix(r"\\") {
        Some(share) => share.replace('\\', "/"),
        None if !shown.starts_with('/') => format!("/{shown}"),
        None => shown,
    };
    for b in shown.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => out.push(b as char),
            // (a drive's colon, as VS Code writes it)
            b':' => out.push_str("%3A"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_units() {
        let text = "a\nλx = 𝕏\n";
        let lines = Lines::new(text, Encoding::Utf16);
        // `x` after a two-byte λ is the second unit
        assert_eq!(lines.line_col(4), (1, 1));
        assert_eq!(lines.offset(1, 1), 4);
        // `𝕏` is two units, four bytes
        let after = text.len() - 1;
        assert_eq!(lines.line_col(after), (1, 7));
        assert_eq!(lines.offset(1, 7), after);
        // past the end of a line is its end
        assert_eq!(lines.offset(0, 99), 1);
        assert_eq!(lines.offset(9, 0), text.len());
    }

    /// A `\r` alone ends a line, as `\n` and `\r\n` do.
    #[test]
    fn a_carriage_return_alone_ends_a_line() {
        for text in ["ab\ncd", "ab\r\ncd", "ab\rcd"] {
            let lines = Lines::new(text, Encoding::Utf16);
            let at = text.find('d').unwrap();
            assert_eq!(lines.line_col(at), (1, 1), "{text:?}");
            assert_eq!(lines.offset(1, 1), at, "{text:?}");
            assert_eq!(lines.offset(0, 9), 2, "{text:?}");
        }
    }

    #[test]
    fn positions_count_bytes_when_asked() {
        let lines = Lines::new("λx", Encoding::Utf8);
        assert_eq!(lines.line_col(2), (0, 2));
        // (inside a character: back to its start)
        assert_eq!(lines.offset(0, 1), 0);
    }

    #[test]
    fn uris_and_paths() {
        if cfg!(windows) {
            return;
        }
        assert_eq!(path_of("file:///home/a%20b/M%C3%A9.idl"), Some(PathBuf::from("/home/a b/Mé.idl")));
        assert_eq!(uri_of(Path::new("/home/a b/Mé.idl")), "file:///home/a%20b/M%C3%A9.idl");
        assert_eq!(path_of("untitled:Untitled-1"), None);
    }

    /// A path canonicalised on Windows is written `\\?\C:\..`: a URI of
    /// that went nowhere, so going to a definition in a module the editor
    /// did not have open (one of Std's) did nothing there. Written as text,
    /// these are the same on any system.
    #[test]
    fn a_windows_path_is_the_uri_vs_code_writes() {
        let cases = [
            (r"\\?\C:\Users\chris\AppData\Local\idyll\std-0123\Maybe.idl", "file:///C%3A/Users/chris/AppData/Local/idyll/std-0123/Maybe.idl"),
            (r"C:\Users\chris\Maybe.idl", "file:///C%3A/Users/chris/Maybe.idl"),
            (r"\\?\UNC\server\share\Maybe.idl", "file://server/share/Maybe.idl"),
            (r"\\server\share\Maybe.idl", "file://server/share/Maybe.idl"),
        ];
        for (path, uri) in cases {
            assert_eq!(uri_of(Path::new(path)), uri, "{path}");
        }
    }
}

/// How a text was edited into another: the bytes the two have in common at
/// the start, and at the end. A place outside what changed is at a place
/// of the other; one inside it is at none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shift {
    prefix: usize,
    old_tail: usize,
    new_tail: usize,
}

impl Shift {
    pub fn between(old: &str, new: &str) -> Shift {
        let (a, b) = (old.as_bytes(), new.as_bytes());
        let mut prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
            prefix -= 1;
        }
        let room = a.len().min(b.len()) - prefix;
        let mut suffix = a.iter().rev().zip(b.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
        while !old.is_char_boundary(a.len() - suffix) || !new.is_char_boundary(b.len() - suffix) {
            suffix -= 1;
        }
        Shift { prefix, old_tail: a.len() - suffix, new_tail: b.len() - suffix }
    }

    /// The byte of the old text at the byte `at` of the new.
    pub fn to_old(&self, at: usize) -> Option<usize> {
        if at <= self.prefix {
            Some(at)
        } else if at >= self.new_tail {
            Some(at - self.new_tail + self.old_tail)
        } else {
            None
        }
    }

    /// The byte of the new text at the byte `at` of the old.
    pub fn to_new(&self, at: usize) -> Option<usize> {
        if at <= self.prefix {
            Some(at)
        } else if at >= self.old_tail {
            Some(at - self.old_tail + self.new_tail)
        } else {
            None
        }
    }

    /// Where the change starts, in either text.
    pub fn start(&self) -> usize {
        self.prefix
    }

    /// The bytes `span` of the old text in the new, if neither end changed.
    pub fn span_to_new(&self, (s, e): (usize, usize)) -> Option<(usize, usize)> {
        // (a span the edit is inside of, or crosses, changed)
        if e <= self.prefix || s >= self.old_tail { Some((self.to_new(s)?, self.to_new(e)?)) } else { None }
    }
}

#[cfg(test)]
mod shift_tests {
    use super::Shift;

    #[test]
    fn places_outside_an_edit_move_with_it() {
        let old = "f x = x\ng y = y\n";
        let new = "f x = x +\ng y = y\n";
        let s = Shift::between(old, new);
        assert_eq!(s.to_new(2), Some(2));
        assert_eq!(s.to_new(10), Some(12));
        assert_eq!(s.to_old(12), Some(10));
        assert_eq!(s.to_old(8), None);
        assert_eq!(s.span_to_new((8, 9)), Some((10, 11)));
        assert_eq!(s.span_to_new((0, 1)), Some((0, 1)));
    }
}

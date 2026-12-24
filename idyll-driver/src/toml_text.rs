//! Strings as a manifest and the lockfile write them.
//!
//! Both files are read a line at a time rather than by a TOML library (see
//! [`crate::package`]), so what a value may hold is decided here, once, for
//! the reader and the writer alike. A string is written with `"` and `\`
//! escaped and every control character as `\uXXXX`, so that nothing in a
//! name, a path or a URL can end a value or a line early; and read back with
//! those escapes undone.
//!
//! Only those escapes are read. A backslash before anything else is kept as
//! it is: Windows paths have long been written as `"..\util"`, and reading
//! `\u`, `\t` or `\n` in them as TOML's escapes would quietly change the path.
//! A single-quoted (literal) string is read as TOML reads one, with no escapes
//! at all.

/// `text` as a quoted string, safe to write after `=` on a line of its own.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The text of a quoted value -- `"…"` or `'…'` with nothing after it but
/// spaces -- or `None` when `value` is not one string.
pub fn string(value: &str) -> Option<String> {
    let v = value.trim();
    if let Some(rest) = v.strip_prefix('\'') {
        let (inner, after) = rest.split_once('\'')?;
        return after.trim().is_empty().then(|| inner.to_string());
    }
    let rest = v.strip_prefix('"')?;
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return rest[i + 1..].trim().is_empty().then_some(out),
            '\\' => {
                let after = &rest[i + 1..];
                let hex = |n: usize| {
                    after
                        .get(1..1 + n)
                        .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
                        .and_then(|h| u32::from_str_radix(h, 16).ok())
                        .and_then(char::from_u32)
                };
                match after.chars().next() {
                    Some(e @ ('"' | '\\')) => {
                        out.push(e);
                        chars.next();
                    }
                    Some('u') if hex(4).is_some() => {
                        out.push(hex(4).unwrap_or_default());
                        for _ in 0..5 {
                            chars.next();
                        }
                    }
                    Some('U') if hex(8).is_some() => {
                        out.push(hex(8).unwrap_or_default());
                        for _ in 0..9 {
                            chars.next();
                        }
                    }
                    // anything else is a backslash, as it always was
                    _ => out.push('\\'),
                }
            }
            c => out.push(c),
        }
    }
    // no closing quote
    None
}

/// The byte where a quoted string that starts at `start` of `text` ends (one
/// past its closing quote), or `text.len()` if it does not.
pub fn string_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let q = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if q == b'"' => i += 2,
            b if b == q => return i + 1,
            _ => i += 1,
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_what_is_read() {
        for text in [
            "plain",
            "",
            "with \"quotes\" and \\ a backslash",
            "X$(touch${IFS}/tmp/x)",
            "line\nbreak and\ttab and \u{1b}[0m",
            "C:\\Users\\me\\util",
            "ü and 🦀",
        ] {
            let written = quote(text);
            assert!(!written[1..written.len() - 1].contains(|c: char| c.is_control()), "{written:?}");
            assert_eq!(string(&written).as_deref(), Some(text), "{written}");
        }
    }

    #[test]
    fn a_backslash_before_anything_else_is_kept() {
        assert_eq!(string(r#""..\util""#).as_deref(), Some("..\\util"));
        assert_eq!(string(r#""C:\tools\new""#).as_deref(), Some("C:\\tools\\new"));
        assert_eq!(string(r#""a\u0041b""#).as_deref(), Some("aAb"));
    }

    #[test]
    fn a_literal_string_has_no_escapes() {
        assert_eq!(string(r"'C:\x\y'").as_deref(), Some("C:\\x\\y"));
    }

    #[test]
    fn anything_after_the_string_makes_it_not_one() {
        assert_eq!(string(r#""a" junk"#), None);
        assert_eq!(string(r#""a"#), None);
        assert_eq!(string("bare"), None);
        assert_eq!(string(r#""a\"b""#).as_deref(), Some("a\"b"));
    }

    #[test]
    fn where_a_string_ends() {
        let t = r#""a\"b", next"#;
        assert_eq!(&t[..string_end(t, 0)], r#""a\"b""#);
        assert_eq!(string_end("'x' y", 0), 3);
    }
}

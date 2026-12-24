//! The framing the language server and the debug adapter read their
//! messages in, the base protocol LSP and DAP share: headers, each a line,
//! `Content-Length: n` among them, a blank line, then `n` bytes of JSON.
//!
//! What is read is bounded: a header line, and a body, longer than any an
//! editor sends are not taken into memory (a length the size of the address
//! space would otherwise be allocated before a byte of it is read).

use std::io::{self, BufRead, Read};

/// The longest a header line may be: `Content-Length` and `Content-Type`
/// are a few dozen bytes.
pub const MAX_HEADER: usize = 8 << 10;

/// The longest a body may be: a whole file's text, which an editor sends
/// on opening and changing one, is far shorter.
pub const MAX_BODY: usize = 64 << 20;

/// What was read of one message.
#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    /// Its body.
    Body(Vec<u8>),
    /// One longer than [`MAX_BODY`], read past.
    TooLong(usize),
}

/// The next message's body, or `None` at the end of the input: where it
/// ends, or where what is read cannot be a header (a line longer than
/// [`MAX_HEADER`]), after which nothing can be told apart.
pub fn read_frame(input: &mut impl BufRead) -> Option<Frame> {
    let mut length = None;
    loop {
        let mut line = Vec::new();
        input.by_ref().take(MAX_HEADER as u64 + 1).read_until(b'\n', &mut line).ok()?;
        if line.is_empty() {
            return None;
        }
        if line.len() > MAX_HEADER {
            return None;
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end();
        if line.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            length = v.trim().parse::<usize>().ok();
        }
    }
    let length = length?;
    if length > MAX_BODY {
        let skipped = io::copy(&mut input.by_ref().take(length as u64), &mut io::sink()).ok()?;
        return (skipped == length as u64).then_some(Frame::TooLong(length));
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body).ok()?;
    Some(Frame::Body(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_read() {
        let mut input = &b"Content-Length: 2\r\n\r\n{}Content-Length: 4\r\n\r\nnull"[..];
        assert_eq!(read_frame(&mut input), Some(Frame::Body(b"{}".to_vec())));
        assert_eq!(read_frame(&mut input), Some(Frame::Body(b"null".to_vec())));
        assert_eq!(read_frame(&mut input), None);
    }

    /// A length longer than any message is not allocated: what it says is
    /// read past, and the next message read.
    #[test]
    fn a_length_too_long_is_read_past() {
        let huge = format!("Content-Length: {}\r\n\r\n", u64::MAX);
        assert_eq!(read_frame(&mut huge.as_bytes()), None);
        let long = MAX_BODY + 1;
        let mut text = format!("Content-Length: {long}\r\n\r\n").into_bytes();
        text.extend(std::iter::repeat_n(b'x', long));
        text.extend(b"Content-Length: 2\r\n\r\n{}");
        let mut input = &text[..];
        assert_eq!(read_frame(&mut input), Some(Frame::TooLong(long)));
        assert_eq!(read_frame(&mut input), Some(Frame::Body(b"{}".to_vec())));
    }

    /// A header line longer than any header ends the input, and only that
    /// much of it is read.
    #[test]
    fn a_header_too_long_ends_the_input() {
        let text = vec![b'x'; MAX_HEADER * 4];
        let mut input = &text[..];
        assert_eq!(read_frame(&mut input), None);
        assert_eq!(input.len(), MAX_HEADER * 4 - MAX_HEADER - 1);
    }
}

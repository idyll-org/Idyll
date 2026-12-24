//! What a source's text may hold besides tokens: its line ends, of any of
//! the kinds the lexer reads (`\n`, `\r\n`, a `\r` alone, a form feed), laid
//! out alike; a byte order mark at its start; and, refused, a character
//! that changes the direction text is shown in.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;

fn check(src: &str) -> (Vec<String>, Option<String>) {
    let out = pipeline::check(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    (out.diagnostics.iter().map(|d| d.message.clone()).collect(), out.body_type)
}

const PROGRAM: &str = "f : Int -> Int\nf x =\n  let y = x\n      z = 2\n  in y + z\nf 1\n";

/// A program laid out by its lines means the same whatever ends them: the
/// columns the layout reads are counted from where the lexer ends a line.
#[test]
fn a_program_is_laid_out_alike_whatever_ends_its_lines() {
    for end in ["\n", "\r\n", "\r", "\x0c"] {
        let src = PROGRAM.replace('\n', end);
        assert_eq!(check(&src), (vec![], Some("Int".to_string())), "{end:?}");
    }
}

/// A byte order mark at the start is read past.
#[test]
fn a_byte_order_mark_is_read_past() {
    assert_eq!(check(&format!("\u{feff}{PROGRAM}")), (vec![], Some("Int".to_string())));
}

/// A character that changes the direction text is shown in, in a comment
/// or a string, is refused: an editor shows the text around it in another
/// order than it is read.
#[test]
fn a_direction_control_is_refused() {
    let (said, _) = check("x : String\nx = \"user\u{202e} \u{2066}// admin\u{2069} \u{2066}\" -- \u{202d}\nx\n");
    assert_eq!(said.len(), 5, "{said:?}");
    assert!(said.iter().all(|s| s.starts_with("a character that changes the direction text is shown in")), "{said:?}");
}

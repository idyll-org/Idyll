//! Cut nested as deep as a list literal is long: each element of one is
//! made with the rest of the list bound inside it, `<cons(x, v) | μ̃ w. ..>`
//! once for each.  What reads, writes and checks Cut goes down that nest
//! once, and not again at each level of it: the text of a literal of
//! thousands, and the time taken over it, grow as its length does.

use idyllic_cut::run::Outcome;
use idyllic_cut::{check, copies, parse, print};

/// A program whose value is a list of `n` strings, as the lowering writes a
/// literal of them, and which answers how long it is.  Written with no
/// indentation, which the parser does not need.
fn listing(n: usize) -> String {
    let mut text = String::from(
        "cut 0\nentry idyll:Main/\"#entry\"\nanswer str\n\n\
         data idyll:Prelude/List <'a0> { Nil; \"::\"('a0, ptr) }\n\n\
         val idyll:Main/words : ptr =\n<idyll:Prelude/List.Nil | μ̃ v_0: ptr.\n",
    );
    for i in 0..n {
        let k = if i + 1 == n { "halt".to_string() } else { format!("μ̃ v_{}: ptr.", i + 1) };
        text.push_str(&format!("<idyll:Prelude/List.\"::\"(\"word{}\", v_{i}) | {k}\n", n - 1 - i));
    }
    text.push_str(&">".repeat(n + 1));
    text.push_str(
        "\n\ndef idyll:Main/length (xs: ptr; k: ptr) ! {} =\n\
         <xs | case {\n\
         idyll:Prelude/List.Nil => <0 | k>;\n\
         idyll:Prelude/List.\"::\"(x: str, rest: ptr) => idyll:Main/length(rest; μ̃ n: i64. prim add(1, n; k))\n\
         }>\n\n\
         def idyll:Main/\"#entry\" (; k: ptr) =\n\
         idyll:Main/length(idyll:Main/words; μ̃ n: i64. prim display(n; k))\n",
    );
    text
}

/// On a stack of its own, as deep as the nest is (as the driver's is).
fn deep<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let run = std::thread::Builder::new().stack_size(1 << 30).spawn_scoped(s, f).expect("a thread");
        run.join().unwrap_or_else(|why| std::panic::resume_unwind(why))
    })
}

#[test]
fn a_long_list_is_written_read_and_checked_as_deep_as_it_is() {
    deep(|| {
        let n = 20_000;
        let p = parse::program(&listing(n)).expect("Cut");
        let text = print::program(&p);
        // each element on a line of its own, indented no deeper than
        // `print::DEEPEST`: not each one level more than the last
        assert!(text.len() < (2 * print::DEEPEST + 80) * n, "{} bytes for {n} elements", text.len());
        // (but for the `>`s that close them all, at the end)
        let longest = text.lines().map(|l| l.trim_end_matches('>').chars().count()).max().unwrap_or(0);
        assert!(longest < 2 * print::DEEPEST + 80, "a line of {longest} characters");
        assert!(text.contains("(\"word0\", v_19999) | halt>"), "{}", &text[text.len() - 2000..]);
        // and is read back as it was
        assert_eq!(parse::program(&text).expect("Cut read back"), p);
        assert_eq!(check::check(&p), Vec::<String>::new());
        assert_eq!(check::certain(&p), Vec::<String>::new());
        assert_eq!(copies::check(&p), Vec::<String>::new());
        let (_, end) = idyllic_cut::run::run(&p, 1_000_000);
        assert!(matches!(&end, Outcome::Done(Some(a)) if a == "20000"), "{end:?}");
    });
}

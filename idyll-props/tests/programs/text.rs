//! Numbers and text: what Std reads, writes and takes apart, on any text and
//! any numbers, against what Rust does with the same ones.

use super::*;
use idyllic_builtins::num::{fmt_float, fmt_float32};
use idyllic_builtins::strings;
use idyllic_world::World;
use proptest::prelude::*;

/// What a line of a program is to come to: a term of type `String`, and the
/// text, which has no line end in it.
type Line = (String, String);

/// What the lines use.
const USES: &str = "\
use Std.Bytes (stringToBytes, bytesToString, bytesToHex, bytesFromHex, bytesSetU16LE, bytesGetU16LE, bytesSetU16BE, bytesGetU16BE, bytesSetU32LE, bytesGetU32LE, bytesSetU32BE, bytesGetU32BE, bytesSetU64LE, bytesGetU64LE, bytesSetU64BE, bytesGetU64BE)
use Std.Char as C
use Std.Json as J
use Std.Num.Float (fromDecimal)
use Std.String as S

yes : Bool -> String
yes b = if b then \"yes\" else \"no\"

int : Maybe Int -> String
int (Just n) = showInt n
int Nothing = \"none\"

json : String -> String
json s = case J.parse s of
  Ok j -> (case J.asFloat j of
    Just x -> floatShow x
    Nothing -> \"no number\")
  Err _ -> \"refused\"

through : String -> String
through s = case J.parse (J.render (J.jString s)) of
  Ok j -> (case J.asString j of
    Just t -> yes (s == t)
    Nothing -> \"no string\")
  Err e -> \"refused\"

codes : List Char -> String
codes Nil = \"\"
codes (c :: cs) = showInt (charCode c) ++ \" \" ++ codes cs

unhex : String -> String
unhex s = case bytesFromHex s of
  Just b -> bytesToString b
  Nothing -> \"none\"

";

/// Lines, each printed by the interpreter, by Glade and by Silo, and by the
/// Cut test machine if it does all of what they ask, are what they are to be.
fn agree_on(lines: &[Line]) -> Result<(), String> {
    let mut text = USES.to_string();
    for (i, (is, _)) in lines.iter().enumerate() {
        text += &format!("line{i} : () -> String\nline{i} _ = {is}\n\n");
    }
    // (in a list, as a `let` in a `let` goes no deeper than is needed)
    let all = (0..lines.len()).rev().fold(String::from("Nil"), |rest, i| format!("line{i} :: {rest}"));
    text += "every : List (() -> String) -> () ! Console\nevery Nil = ()\nevery (f :: fs) = let u = putStrLn (f ()) in every fs\n\n";
    text += &format!("main : () -> () ! Console\nmain _ = every ({all})\n");
    let out = compiled(&text)?;
    let cut = out.cut.as_deref().ok_or("there is no Cut")?;
    let mut world = World::captured();
    let ended = idyll_eval::evaluate_in(out.checked.as_ref().ok_or("it was not checked")?, 100 * FUEL, &mut world);
    if !matches!(ended, Some(Ok(_))) {
        return Err(format!("the interpreter does not end\n{:?}", ended.map(|r| r.map(|o| o.answer))));
    }
    let program = idyllic_cut::parse::program(cut)?;
    // (it does few of the runtimes' operations, and says which it does not)
    let here = match idyllic_cut::run::run(&program, 100 * FUEL as usize) {
        (printed, Outcome::Done(_)) => Some(printed),
        (_, Outcome::Unsupported(_)) => None,
        (_, other) => return Err(format!("its Cut does not end\n{other:?}")),
    };
    let same = |who: &str, printed: &str| {
        let printed: Vec<&str> = printed.split('\n').collect();
        let wrong = lines.iter().enumerate().find(|(i, (_, wanted))| printed.get(*i) != Some(&wanted.as_str()));
        match wrong {
            None => Ok(()),
            Some((i, (is, wanted))) => Err(format!("{who} is wrong\n{is}\nis {:?}, not {wanted:?}", printed.get(i))),
        }
    };
    same("the interpreter", &world.into_output())?;
    here.map_or(Ok(()), |printed| same("Cut", &printed))?;
    same("Glade", &ran(Runtime::Glade, &[], cut)?)?;
    same("Silo", &ran(Runtime::Silo, &["-O0"], cut)?)
}

/// `s` as a literal: what is not ASCII as it is, or as an escape.
fn quoted(s: &str, escape: bool) -> String {
    let one = |c: char| match c {
        '"' | '\\' | '$' => format!("\\{c}"),
        ' '..='~' => c.to_string(),
        c if escape || c.is_control() || !c.is_alphanumeric() => format!("\\u{{{:x}}}", c as u32),
        c => c.to_string(),
    };
    format!("\"{}\"", s.chars().map(one).collect::<String>())
}

fn yes(b: bool) -> String {
    if b { "yes" } else { "no" }.into()
}

/// Text with what goes wrong in it: characters of every length in UTF-8, the
/// first and last of each, quotes, and nothing; and what may be a number.
fn any_text() -> impl Strategy<Value = String> {
    let odd = proptest::sample::select(vec![
        '\0', '\n', '\r', '\t', '"', '\'', '\\', '$', '{', '}', ',', '-', '0', '\u{1e}', '\u{1f}', '\u{7f}', '\u{80}', '\u{7ff}', '\u{800}', '\u{d7ff}', '\u{e000}',
        '\u{feff}', '\u{fffd}', '\u{ffff}', '\u{10000}', '\u{10ffff}', 'é', 'e', '\u{301}', 'ß', 'İ', '\u{202e}', '𝟙',
    ]);
    let text = proptest::collection::vec(prop_oneof![2 => proptest::char::range('a', 'e'), 2 => odd, 1 => any::<char>()], 0..12).prop_map(String::from_iter);
    prop_oneof![4 => text, 1 => "[-+]?[0-9]{0,2}", 1 => "-?[0-9]{18,20}"]
}

/// The lines two strings and a place in the first are asked.
fn lines_of_text((s, t, at, escape): &(String, String, i64, bool)) -> Vec<Line> {
    let (a, b) = (quoted(s, *escape), quoted(t, *escape));
    let n = |n: usize| n.to_string();
    let codes = |s: &str| s.chars().map(|c| format!("{} ", c as u32)).collect::<String>();
    let whole = format!("{s}{t}{s}");
    let sep = if t.is_empty() { "," } else { t.as_str() };
    vec![
        (format!("showInt (S.byteLength {a})"), n(s.len())),
        (format!("showInt (S.charLength {a})"), n(s.chars().count())),
        (format!("codes (S.chars {a})"), codes(s)),
        (format!("yes (S.fromChars (S.chars {a}) == {a})"), yes(true)),
        (format!("yes (bytesToString (stringToBytes {a}) == {a})"), yes(true)),
        (format!("bytesToHex (stringToBytes {a})"), strings::to_hex(s.as_bytes())),
        (format!("yes (unhex (bytesToHex (stringToBytes {a})) == {a})"), yes(true)),
        (format!("yes ({a} == {b})"), yes(s == t)),
        (format!("yes ({a} < {b})"), yes(s < t)),
        (format!("showInt (stringCompare {a} {b})"), strings::compare(s, t).to_string()),
        (format!("codes (S.chars (stringSlice {a} {at} {}))", at + 4), codes(&strings::slice(s, *at, at + 4))),
        (format!("showInt (stringIndexOf ({a} ++ {b} ++ {a}) {b} {at})"), strings::index_of(&whole, t, *at).to_string()),
        (format!("yes (S.join {sep} (S.split {sep} ({a} ++ {b} ++ {a})) == {a} ++ {b} ++ {a})", sep = quoted(sep, *escape)), yes(true)),
        (format!("yes (S.startsWith {a} ({a} ++ {b}))"), yes(true)),
        (format!("yes (S.endsWith {b} ({a} ++ {b}))"), yes(true)),
        (format!("codes (S.chars (S.toUpper {a}))"), codes(&s.to_ascii_uppercase())),
        (format!("through {a}"), yes(true)),
        (format!("int (S.toInt {a})"), read_int(s).map_or("none".into(), |n| n.to_string())),
    ]
}

/// What `Std.String.toInt` reads: digits, and a `-` before them.
fn read_int(s: &str) -> Option<i64> {
    s.parse().ok().filter(|_| !s.starts_with('+'))
}

/// What is nearly a number, or only just one.
const NEARLY: [&str; 12] =
    ["", "-", "+", "-0", "007", "--1", "1-", "+1", " 1", "9223372036854775807", "9223372036854775808", "-9223372036854775808"];

#[test]
fn text_is_taken_apart_and_put_together_everywhere() {
    let one = (any_text(), any_text(), -2i64..12, any::<bool>());
    let show = |all: &Vec<(String, String, i64, bool)>| format!("on:\n{all:#?}");
    check::holds("text_is_taken_apart_and_put_together_everywhere", 4, proptest::collection::vec(one, 1..12), show, |all| {
        let read = |s: &&str| (format!("int (S.toInt \"{s}\")"), read_int(s).map_or("none".into(), |n| n.to_string()));
        agree_on(&all.iter().flat_map(lines_of_text).chain(NEARLY.iter().map(read)).collect::<Vec<_>>())
    });
}

/// Numbers as text: digits, a point somewhere in them, and a power of ten.
fn decimal() -> impl Strategy<Value = (String, i32)> {
    let digits = prop_oneof![
        // as a float's own text is, and more than one holds
        any::<u64>().prop_map(|n| n.to_string()),
        "[0-9]{1,40}",
        // half way between two floats, or next to it
        (1u64 << 52..1 << 53, prop_oneof![Just(0u64), Just(1)], 0u32..12).prop_map(|(m, more, by)| ((u128::from(2 * m + 1) << by) + u128::from(more)).to_string()),
    ];
    (digits, prop_oneof![Just(0), -30i32..30, -345i32..310])
}

/// The lines a number of each kind is asked.
fn lines_of_numbers((n, x, y, (digits, e), past): &(i64, f64, f32, (String, i32), i128)) -> Vec<Line> {
    let float = |x: f64| idyll_props::generate::print::float(x);
    let near: f64 = format!("{digits}e{e}").parse().expect("a number");
    // (JSON's numbers have no zero before others)
    let whole = digits.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let bytes = |order: &str, w: u32| format!("yes (toInt (bytesGetU{w}{order} (bytesSetU{w}{order} (stringToBytes \"abcdefghij\") 1 ({n})) 1) == toInt (toUInt{w} ({n})))");
    let mut out = vec![
        (format!("showInt ({n})"), n.to_string()),
        (format!("int (S.toInt (showInt ({n})))"), n.to_string()),
        (format!("int (S.toInt \"{past}\")"), read_int(&past.to_string()).map_or("none".into(), |n| n.to_string())),
        (format!("showInt (floor (toFloat ({n})))"), ((*n as f64).floor() as i64).to_string()),
        (format!("floatShow {}", float(*x)), fmt_float(*x)),
        (format!("float32Show (floatToFloat32 {})", float((*y).into())), fmt_float32(*y)),
        (format!("float32Show (floatToFloat32 {})", float(*x)), fmt_float32(*x as f32)),
        (format!("floatShow (fromDecimal \"{digits}\" ({e}))"), fmt_float(near)),
        (format!("json \"{whole}e{e}\""), if near.is_finite() { fmt_float(near) } else { String::new() }),
        (format!("json (J.render (J.Json.Float {}))", float(*x)), if x.is_finite() { fmt_float(*x) } else { "no number".into() }),
    ];
    // (what a number past the largest is read as is Json's to say)
    out.retain(|(_, wanted)| !wanted.is_empty());
    for w in [16, 32, 64] {
        out.extend(["LE", "BE"].map(|order| (bytes(order, w), yes(true))));
    }
    out
}

#[test]
fn numbers_are_written_and_read_everywhere() {
    let float = any::<u64>().prop_map(f64::from_bits);
    let near_whole = (any::<i32>(), -4i32..5).prop_map(|(n, e)| f64::from(n) * 10f64.powi(e));
    let floats = prop_oneof![float, near_whole];
    let float32 = any::<u32>().prop_map(f32::from_bits);
    let past = any::<i128>().prop_flat_map(|n| (Just(n), 0u32..128)).prop_map(|(n, by)| n >> by);
    let one = (any::<i64>(), floats, float32, decimal(), past);
    let show = |all: &Vec<(i64, f64, f32, (String, i32), i128)>| format!("on:\n{all:#?}");
    check::holds("numbers_are_written_and_read_everywhere", 4, proptest::collection::vec(one, 1..15), show, |all| {
        agree_on(&all.iter().flat_map(lines_of_numbers).collect::<Vec<_>>())
    });
}

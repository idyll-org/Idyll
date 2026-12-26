//! Conditional compilation, `@cfg(..)`: what a declaration's condition
//! leaves out under a package's [`Cfg`] is gone before anything else reads
//! it (see `idyllic_parser::cfg`). IdyllBoot/ reads `@cfg` too, and is compared
//! with this compiler on its own corners of it (`tests/boot.rs`'s
//! `CFG_CORNERS`), each under several configurations.

use idyllic::pipeline::{self, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use idyllic_parser::Cfg;

const OPTIONS: Options = Options {
    debug: false,
    style: OutputStyle::PLAIN,
    live: false,
};

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

/// A linux debug build on Glade, with these flags.
fn linux(flags: &str) -> Cfg {
    Cfg {
        os: "linux".into(),
        arch: "x86_64".into(),
        ..Cfg::host()
    }
    .with_flags(flags)
}

fn package(root: &str, others: &[(&str, &str)], cfg: Cfg) -> PackageSource {
    let mut modules = vec![ModuleFile {
        path: Vec::new(),
        file: "src/Main.idl".into(),
        text: root.into(),
    }];
    for (path, text) in others {
        let path: Vec<String> = path.split('.').map(String::from).collect();
        let file = format!("src/{}.idl", path.join("/"));
        modules.push(ModuleFile {
            path,
            file,
            text: (*text).into(),
        });
    }
    PackageSource {
        name: "App".into(),
        version: None,
        linear: false,
        modules,
        cfg,
        root: None,
    }
}

fn run(root: &str, cfg: Cfg) -> pipeline::Output {
    pipeline::run_package(&package(root, &[], cfg), &OPTIONS, Vec::new())
}

/// What running `root` printed under `cfg`, which must check.
fn printed(root: &str, cfg: Cfg) -> String {
    let out = run(root, cfg);
    assert!(out.diagnostics.is_empty(), "{root}\n{:#?}", diags(&out));
    out.printed
}

const GREET: &str = r#"@cfg(windows)
newline : String
newline = "\r\n"

@cfg(not(windows))
newline : String
newline = "\n"

@cfg(feature = "fancy")
greet : String -> String
greet name = "** Hello, " ++ name ++ "! **"

@cfg(not(feature = "fancy"))
greet : String -> String
greet name = "Hello, " ++ name ++ "."

@cfg(debug)
log : String -> () ! Console
log msg = putStrLn ("[debug] " ++ msg)

@cfg(release)
log : String -> () ! Console
log msg = ()

main : () -> () ! Console
main () =
  let u = log "starting" in
  putStr (greet "Ann" ++ newline)
"#;

#[test]
fn two_definitions_of_a_name_under_opposite_conditions() {
    assert_eq!(printed(GREET, linux("")), "[debug] starting\nHello, Ann.\n");
    assert_eq!(
        printed(GREET, linux("feature=fancy")),
        "[debug] starting\n** Hello, Ann! **\n"
    );
    let release = Cfg {
        profile: "release".into(),
        ..linux("")
    };
    assert_eq!(printed(GREET, release), "Hello, Ann.\n");
    let windows = Cfg {
        os: "windows".into(),
        ..linux("")
    };
    assert_eq!(printed(GREET, windows), "[debug] starting\nHello, Ann.\r\n");
}

#[test]
fn conditions_combine_and_every_cfg_must_hold() {
    let src = r#"@cfg(all(unix, not(test)))
a : Int
a = 1

@cfg(all(unix, test))
a : Int
a = 2

@cfg(any(os = "macos", arch = "x86_64"))
@cfg(fast)
b : Int
b = 10

@cfg(not(all(any(os = "macos", arch = "x86_64"), fast)))
b : Int
b = 20

@cfg(backend = "silo")
c : Int
c = 100

@cfg(not(backend = "silo"))
c : Int
c = 200

main () = printInt (a + b + c)
"#;
    assert_eq!(printed(src, linux("")), "221\n");
    assert_eq!(printed(src, linux("fast")), "211\n");
    assert_eq!(
        printed(
            src,
            Cfg {
                test: true,
                ..linux("fast")
            }
        ),
        "212\n"
    );
    assert_eq!(
        printed(
            src,
            Cfg {
                backend: "silo".into(),
                arch: "aarch64".into(),
                ..linux("fast")
            }
        ),
        "121\n"
    );
}

#[test]
fn a_left_out_declaration_cannot_be_named() {
    let src = "@cfg(gpu)\nfast : Int\nfast = 1\n\nmain () = printInt fast\n";
    let out = run(src, linux(""));
    assert!(out.has_errors(), "{:#?}", diags(&out));
    assert!(
        diags(&out).iter().any(|d| d.contains("fast")),
        "{:#?}",
        diags(&out)
    );
    assert_eq!(printed(src, linux("gpu")), "1\n");
}

#[test]
fn data_effects_uses_records_and_instances_are_left_out_too() {
    let src = r#"@cfg(windows)
use Std.Collections.List (length)

@cfg(unix)
data Shape = Circle Int | Square Int

@cfg(windows)
data Shape = Triangle

@cfg(unix)
record Point = { x : Int, y : Int }

@cfg(windows)
effect Ask where
  ask : String -> String

@cfg(unix)
@test
works : () -> ()
works u = ()

@cfg(unix)
@pub
area : Shape -> Int
area (Shape.Circle r) = 3 * r * r
area (Shape.Square w) = w * w

main () = printInt (area (Shape.Square 3) + (Point { x = 1, y = 2 }).y)
"#;
    assert_eq!(printed(src, linux("")), "11\n");
}

#[test]
fn a_module_written_in_a_file_can_be_left_out() {
    let src = r#"@cfg(test)
module Tests where
  checks : Int
  checks = 1

@cfg(not(test))
module Tests where
  checks : Int
  checks = 2

use Tests (checks)

main () = printInt checks
"#;
    assert_eq!(printed(src, linux("")), "2\n");
    assert_eq!(
        printed(
            src,
            Cfg {
                test: true,
                ..linux("")
            }
        ),
        "1\n"
    );
}

#[test]
fn fields_constructors_and_operations_have_conditions_of_their_own() {
    let src = r#"record Settings = {
  name : String,
  @cfg(windows)
  registryKey : String,
}

data Mode
  = Plain
  | @cfg(fast) Turbo

effect Ask where
  ask : String -> String
  @cfg(windows)
  registry : String -> String

describe : Mode -> Int
describe Mode.Plain = 1

main () = printInt (describe Mode.Plain)

s : Settings
s = Settings { name = "x" }
"#;
    assert_eq!(printed(src, linux("")), "1\n");
    // with the constructor, `describe` no longer covers every one
    let out = run(src, linux("fast"));
    assert!(
        out.has_errors(),
        "a constructor turned on is one:\n{:#?}",
        diags(&out)
    );
    // with the field, the record wants it
    let out = run(
        src,
        Cfg {
            os: "windows".into(),
            ..linux("")
        },
    );
    assert!(
        out.has_errors(),
        "a field turned on is one:\n{:#?}",
        diags(&out)
    );
}

#[test]
fn a_constructor_signature_can_be_left_out() {
    let src = r#"data Op : Type where
  Add : Op
  @cfg(fast)
  Mul : Op

count : Op -> Int
count Op.Add = 1

main () = printInt (count Op.Add)
"#;
    assert_eq!(printed(src, linux("")), "1\n");
}

#[test]
fn a_value_a_built_in_key_never_has_is_an_error() {
    let out = run(
        "@cfg(os = \"linx\")\nx : Int\nx = 1\n\nmain () = printInt 1\n",
        linux(""),
    );
    assert_eq!(
        diags(&out),
        [
            "`os` is never \"linx\": it is one of \"linux\", \"macos\", \"windows\", \"android\", \"ios\": in this @cfg"
        ]
    );
    let out = run(
        "@cfg(backend = \"jit\")\nx : Int\nx = 1\n\nmain () = printInt 1\n",
        linux(""),
    );
    assert_eq!(
        diags(&out),
        ["`backend` is never \"jit\": it is one of \"glade\", \"silo\": in this @cfg"]
    );
}

#[test]
fn conditions_that_cannot_be_read_are_errors() {
    let wrong = |cond: &str| {
        diags(&run(
            &format!("@cfg({cond})\nx : Int\nx = 1\n\nmain () = printInt 1\n"),
            linux(""),
        ))
    };
    assert_eq!(
        wrong("os"),
        ["`os` is asked about with a value, as @cfg(os = \"..\"): in this @cfg"]
    );
    assert_eq!(
        wrong("not(unix, windows)"),
        ["`not` takes exactly one condition: in this @cfg"]
    );
    assert_eq!(
        wrong("either(unix)"),
        ["there is no `either(..)`: conditions combine with `all`, `any` and `not`: in this @cfg"]
    );
    assert_eq!(
        wrong("unix, windows"),
        ["@cfg takes one condition, as @cfg(unix) or @cfg(all(unix, not(test))): in this @cfg"]
    );
    // inside a declaration as well
    let out = run(
        "record P = {\n  @cfg(arch = \"mips\")\n  x : Int,\n}\n\nmain () = printInt 1\n",
        linux(""),
    );
    assert_eq!(
        diags(&out),
        ["`arch` is never \"mips\": it is one of \"x86_64\", \"aarch64\": in this @cfg"]
    );
}

#[test]
fn an_expression_or_a_fixity_takes_no_cfg() {
    let out = run(
        "main () = printInt 1\n\n@cfg(unix)\nprintInt 2\n",
        linux(""),
    );
    assert!(out.has_errors());
    let out = run(
        "@cfg(unix)\ninfixl 6 <+>\n\nmain () = printInt 1\n",
        linux(""),
    );
    assert!(
        diags(&out)
            .iter()
            .any(|d| d.contains("@cfg goes on a declaration, not a fixity")),
        "{:#?}",
        diags(&out)
    );
}

#[test]
fn a_file_with_no_cfg_parses_as_it_did() {
    // what IdyllBoot/ is compared on: the same program, whatever the flags
    let src =
        "data T = A | B\n\nf : T -> Int\nf T.A = 1\nf T.B = 2\n\nmain () = printInt (f T.B)\n";
    assert_eq!(
        printed(src, linux("")),
        printed(
            src,
            Cfg {
                test: true,
                ..linux("fast, feature=x")
            }
        )
    );
}

#[test]
fn a_package_built_in_parts_keys_them_on_its_flags() {
    // a module of its own, which a package of several builds as a part
    let util = "@cfg(fast)\n@pub\nspeed : Int\nspeed = 2\n\n@cfg(not(fast))\n@pub\nspeed : Int\nspeed = 1\n";
    let root = "use Util (speed)\n\nmain () = printInt speed\n";
    let slow = pipeline::run_package(
        &package(root, &[("Util", util)], linux("")),
        &OPTIONS,
        Vec::new(),
    );
    assert!(slow.diagnostics.is_empty(), "{:#?}", diags(&slow));
    assert_eq!(slow.printed, "1\n");
    let fast = pipeline::run_package(
        &package(root, &[("Util", util)], linux("fast")),
        &OPTIONS,
        Vec::new(),
    );
    assert_eq!(fast.printed, "2\n");
}

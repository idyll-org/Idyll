//! Records (phase 4 of the roadmap): `record Point = { x : Int, y : Int }`,
//! a data type of one constructor whose fields have names, each of which
//! may mention the fields before it. Built `Point { x = 1, y = 2 }`, read
//! `p.x`, matched `Point { x = a }`, and updated `{ p | x = 3 }`. A field
//! alone, `x`, is `x = x`: `Point { x, y }`, built or matched, and `{ p | x,
//! y = 2 }`.

use idyllic::pipeline::{self, CompiledPackage, Deps, Evaluation, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

/// `value : type`, of a program that must check and run.
fn result(src: &str) -> String {
    let out = pipeline::run(src, &OPTS);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", diags(&out));
    match (&out.evaluation, &out.body_type) {
        (Some(Evaluation::Value(v)), Some(ty)) => format!("{v} : {ty}"),
        other => panic!("{src}\nran to {other:?}"),
    }
}

fn decls(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &OPTS);
    assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", diags(&out));
    out.decls.iter().map(|(x, ty)| format!("{x} : {ty}")).collect()
}

fn rejects(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &OPTS);
    diags(&out)
}

const POINT: &str = "record Point = { x : Int, y : Int }\n\n";

#[test]
fn a_record_is_a_type_its_constructor_and_a_projection_for_each_field() {
    assert_eq!(
        decls("record Pair2 (a : Type) = { first : a, second : a }\n"),
        [
            "Pair2 : (a : Type) -> Type",
            "Pair2.Pair2 : {a : Type} -> (first : [1] a) -> (second : [1] a) -> Pair2 a",
            "Pair2.first : {a : Type} -> (self : [0..1] Pair2 a) -> a",
            "Pair2.second : {a : Type} -> (self : [0..1] Pair2 a) -> a",
        ]
    );
}

#[test]
fn built_with_its_fields_in_any_order_and_read_by_name() {
    assert_eq!(result(&format!("{POINT}Point {{ y = 2, x = 1 }}")), "Point 1 2 : Point");
    assert_eq!(result(&format!("{POINT}(Point {{ x = 3, y = 4 }}).y")), "4 : Int");
    // a field is read as `p.x`, or as its projection, which lives under the
    // type as the constructor does
    let norm = "norm : (p : [] Point) -> Int\nnorm p = p.x * p.x + p.y * p.y\n\n";
    assert_eq!(result(&format!("{POINT}{norm}norm (Point {{ x = 3, y = 4 }})")), "25 : Int");
    assert_eq!(result(&format!("{POINT}Point.x (Point {{ x = 5, y = 6 }})")), "5 : Int");
}

#[test]
fn updated_and_matched_by_name() {
    let moved = "moved : (p : [] Point) -> Point\nmoved p = { p | x = p.x + 10 }\n\n";
    assert_eq!(result(&format!("{POINT}{moved}moved (Point {{ x = 1, y = 2 }})")), "Point 11 2 : Point");
    // a field not named is matched by anything
    let first = "first : (p : [0..1] Point) -> Int\nfirst (Point { x = a }) = a\n\n";
    assert_eq!(result(&format!("{POINT}{first}first (Point {{ x = 7, y = 8 }})")), "7 : Int");
}

#[test]
fn a_field_may_depend_on_the_fields_before_it() {
    let sized = "data Nat = Z | S Nat\nuse Nat.*\n\n\
                 @seq(nil = VNil, cons = VCons)\ndata Vec : Nat -> Type -> Type where\n  VNil : Vec Z a\n  VCons : a -> Vec n a -> Vec (S n) a\nuse Vec.*\n\n\
                 record Sized (a : Type) = { size : Nat, items : Vec size a }\n\n";
    // the projection's type reads the earlier field off the record (its type
    // argument shown, as an implicit argument is in a type)
    let all = decls(sized);
    assert!(all.contains(&"Sized.items : {a : Type} -> (self : [0..1] Sized a) -> Vec (size a self) a".to_string()), "{all:?}");
    assert_eq!(result(&format!("{sized}(Sized {{ size = S (S Z), items = #[1, 2] }}).items")), "VCons 1 (VCons 2 VNil) : Vec (S (S Z)) Int");
    // and a field of the wrong length for the size is a type error
    assert!(!rejects(&format!("{sized}Sized {{ size = S Z, items = #[1, 2] }}")).is_empty());
}

#[test]
fn what_is_wrong_with_a_record_is_said() {
    assert_eq!(rejects(&format!("{POINT}Point {{ x = 1 }}")), ["Point is missing y: a record is built with every one of its fields"]);
    assert_eq!(rejects(&format!("{POINT}Point {{ x = 1, y = 2, z = 3 }}")), ["Point has no field z: its fields are x, y"]);
    assert_eq!(rejects(&format!("{POINT}Point {{ x = 1, x = 2, y = 3 }}")), ["the field x is given twice: given again here"]);
    assert_eq!(rejects("data T = T Int\n\nT { x = 1 }"), ["T is not a record: fields, `{ x = .. }`, are for a type declared with `record`"]);
    // a field is found by its name, among the records in scope
    assert_eq!(rejects(&format!("{POINT}f : (p : [] Point) -> Int\nf p = p.z\n\n1")), ["no record in scope has the field z: reads a record's fields, which this does not name"]);
    assert_eq!(rejects(&format!("{POINT}f : (p : Point) -> Point\nf p = {{ p | z = 1 }}\n\n1")), ["no record in scope has the field z: updates a record's fields, which this does not name"]);
}

/// A package called `App`: the root's text, then each other module's.
fn package(root: &str, others: &[(&str, &str)]) -> PackageSource {
    let mut modules = vec![ModuleFile { path: Vec::new(), file: "src/Main.idl".into(), text: root.into() }];
    for (path, text) in others {
        modules.push(ModuleFile { path: vec![path.to_string()], file: format!("src/{path}.idl"), text: (*text).into() });
    }
    PackageSource { name: "App".into(), version: None, linear: false, modules, cfg: Default::default(), root: None }
}

#[test]
fn a_record_from_another_module_or_package() {
    let geometry = "@pub\nrecord Point = { x : Int, y : Int }\n";
    let main = "use Geometry (Point)\n\n\
                swap : (p : [] Point) -> Point\nswap p = Point { x = p.y, y = p.x }\n\n\
                main () = printInt (swap (Point { x = 1, y = 2 })).x\n";
    let out = pipeline::run_package(&package(main, &[("Geometry", geometry)]), &OPTS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "2\n");
    // and from a package compiled apart: its fields cross with it
    let lib = PackageSource {
        name: "Geo".into(),
        version: None,
        linear: false,
        modules: vec![ModuleFile { path: Vec::new(), file: "Geo/src/Lib.idl".into(), text: geometry.into() }],
        cfg: Default::default(),
        root: None,
    };
    let compiled = pipeline::compile_package_with(&lib, Deps { all: &[], direct: &[], first_unique: 1 << 20, parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false }, &OPTS);
    assert!(compiled.diagnostics.is_empty(), "{:#?}", diags(&compiled));
    let geo: CompiledPackage = compiled.checked.and_then(|c| c.compiled).expect("compiled");
    let app = PackageSource {
        name: "App".into(),
        version: None,
        linear: false,
        modules: vec![ModuleFile {
            path: Vec::new(),
            file: "App/src/Main.idl".into(),
            text: "use Geo (Point)\n\nmain () = printInt (Point { x = 3, y = 4 }).y\n".into(),
        }],
        cfg: Default::default(),
        root: None,
    };
    let out = pipeline::run_package_with(&app, Deps { all: &[&geo], direct: &[("Geo", &geo)], first_unique: 2 << 20, parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false }, &OPTS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.printed, "4\n");
}

#[test]
fn a_field_alone_is_a_field_named_by_a_variable_of_its_name() {
    let src = "record Point = { x : Int, y : Int }\n\n\
               sum : (p : Point) -> Int\nsum (Point { x, y }) = x + y\n\n\
               make : (x : Int) -> (y : Int) -> Point\nmake x y = Point { x, y }\n\n\
               moved : (p : Point) -> (x : Int) -> Point\nmoved p x = { p | x, y = 10 }\n\n\
               swapped : (p : Point) -> Point\nswapped p = let x = p.y; y = p.x in { p | x, y }\n\n\
               (sum (make 1 2), sum (moved (make 1 2) 5), (swapped (make 1 2)).x, sum (Point { x = 3, y = 4 }))\n";
    assert_eq!(result(src), "(3, 15, 2, 7) : (Int, Int, Int, Int)");
}

#[test]
fn an_update_of_one_field_by_a_pun_is_a_rows_tail_and_not_an_update() {
    // `{ p | x }` is a row, as `{Log | e}` is: an update says what a field becomes
    let out = rejects("record Point = { x : Int, y : Int }\n\nmoved : (p : Point) -> (x : Int) -> Point\nmoved p x = { p | x }\n");
    assert!(!out.is_empty());
}


/// Two records with a field of one name, `A` and `B`, both with `name`.
const TWO: &str = "record A = { name : String }\nrecord B = { name : String, age : Int }\n\n";

#[test]
fn records_may_share_a_field_name() {
    // built and matched through the constructor, which says which
    assert_eq!(
        result(&format!("{TWO}a = A {{ name = \"a\" }}\nb = B {{ name = \"b\", age = 3 }}\n\nage : (b : B) -> Int\nage (B {{ age = n }}) = n\n\n(age b, a.name, b.name)")),
        "(3, \"a\", \"b\") : (Int, String, String)"
    );
    // read and updated by the type of what is read or updated
    let both = "rename : (b : B) -> B\nrename b = { b | name = \"z\" }\n\n\
                retitle : (a : A) -> A\nretitle a = { a | name = \"y\" }\n\n";
    assert_eq!(
        result(&format!("{TWO}{both}((rename (B {{ name = \"b\", age = 3 }})).name, (retitle (A {{ name = \"a\" }})).name)")),
        "(\"z\", \"y\") : (String, String)"
    );
    // its type found later in the definition is soon enough to read it
    let later = "first : (b : B) -> String\nfirst b = let read = \\v -> v.name in read b\n\n";
    assert_eq!(result(&format!("{TWO}{later}first (B {{ name = \"q\", age = 1 }})")), "\"q\" : String");
    // an update that names a field only one of them has is that one's
    assert_eq!(result(&format!("{TWO}{{ B {{ name = \"b\", age = 3 }} | age = 4 }}")), "B \"b\" 4 : B");
    // and the records may be declared after what reads them, or in another
    // module
    let after = "older : (b : B) -> B\nolder b = { b | age = b.age + 1, name = b.name }\n\n\
                 record A = { name : String, age : Int }\nrecord B = { name : String, age : Int }\n\n\
                 (older (B { name = \"n\", age = 1 })).age";
    assert_eq!(result(after), "2 : Int");
}

#[test]
fn a_shared_field_whose_record_is_not_known_asks_which() {
    let read = rejects(&format!("{TWO}f b = b.name\n\n1"));
    assert_eq!(read[0], "ambiguous `name`: 2 of the candidates in scope fit here: which one is meant?", "{read:?}");
    let out = pipeline::run(&format!("{TWO}f b = b.name\n\n1"), &OPTS);
    let help = out.diagnostics[0].help.join("\n");
    assert!(help.contains("A.name : (self : [0..1] A) -> String") && help.contains("as `A.name`"), "{help}");
    let update = rejects(&format!("{TWO}f b = {{ b | name = \"q\" }}\n\n1"));
    assert_eq!(update[0], "which record this updates is not known here: A, B have the fields it names: the type of what is updated is not worked out yet", "{update:?}");
    // an annotation says
    assert_eq!(result(&format!("{TWO}f b = {{ (b : A) | name = \"q\" }}\n\n(f (A {{ name = \"p\" }})).name")), "\"q\" : String");
    // and what is neither is said to be
    assert_eq!(
        rejects(&format!("{TWO}f : (n : Int) -> Int\nf n = {{ n | name = \"q\" }}\n\n1")),
        ["`Int` is not a record with the fields this updates: updates a field that A, B have"]
    );
    assert!(rejects(&format!("{TWO}f : (n : Int) -> String\nf n = n.name\n\n1"))[0].starts_with("no `name` in scope has the type needed here"));
}

const GEOMETRY: &str = "@pub\nrecord Point = { x : Int, y : Int }\n\n@pub\nmake : (n : Int) -> Point\nmake n = Point { x = n, y = n + 1 }\n";

/// What a package `App` of `root` and a module `Geometry` evaluates its
/// root's expression to, which must check.
fn with_geometry(root: &str, geometry: &str) -> String {
    let out = pipeline::run_package(&package(root, &[("Geometry", geometry)]), &OPTS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{root}\n{:#?}", diags(&out));
    match &out.evaluation {
        Some(Evaluation::Value(v)) => v.clone(),
        other => panic!("{root}\nran to {other:?}"),
    }
}

#[test]
fn a_record_of_another_module_is_read_however_it_is_named() {
    // its type brought in, or every name of its module, or none
    for using in ["use Geometry (Point, make)\n\n", "use Geometry\n\n", "use Geometry (make)\n\n", "use Geometry as G\n\n"] {
        let (point, make) = if using.contains(" as G") { ("G.Point", "G.make") } else { ("Geometry.Point", "Geometry.make") };
        let root = format!(
            "{using}sum : (p : [] {point}) -> Int\nsum p = p.x + p.y\n\n\
             swap : (p : {point}) -> {point}\nswap p = {{ p | x = p.y, y = p.x }}\n\n\
             first : (p : {point}) -> Int\nfirst ({point} {{ x = a }}) = a\n\n\
             (sum ({point} {{ x = 1, y = 2 }}), (swap ({make} 3)).x, first ({make} 5), ({make} 7).y)\n"
        );
        assert_eq!(with_geometry(&root, GEOMETRY), "(3, 4, 5, 8)", "{using}");
    }
}

#[test]
fn a_record_another_module_keeps_to_itself_is_not_read() {
    let geometry = "record Hidden = { secret : Int }\n\n@pub\nhide : (n : Int) -> Hidden\nhide n = Hidden { secret = n }\n\n@pub\nanswer : Int\nanswer = 1\n";
    let out = pipeline::run_package(&package("use Geometry (hide)\n\n(hide 3).secret\n", &[("Geometry", geometry)]), &OPTS, Vec::new());
    assert_eq!(diags(&out), ["no record in scope has the field secret: reads a record's fields, which this does not name"]);
    let out = pipeline::run_package(&package("use Geometry (hide)\n\n{ hide 3 | secret = 1 }\n", &[("Geometry", geometry)]), &OPTS, Vec::new());
    assert_eq!(diags(&out), ["no record in scope has the field secret: updates a record's fields, which this does not name"]);
}

#[test]
fn records_of_two_modules_may_share_a_field_name() {
    let people = "@pub\nrecord Person = { name : String, age : Int }\n";
    let root = "use People (Person)\n\nrecord Pet = { name : String }\n\n\
                greet : (p : Person) -> String\ngreet p = p.name\n\n\
                call : (p : Pet) -> Pet\ncall p = { p | name = p.name ++ \"!\" }\n\n\
                (greet (Person { name = \"Ada\", age = 36 }), (call (Pet { name = \"Rex\" })).name)\n";
    let out = pipeline::run_package(&package(root, &[("People", people)]), &OPTS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert!(matches!(&out.evaluation, Some(Evaluation::Value(v)) if v == "(\"Ada\", \"Rex!\")"), "{:?}", out.evaluation);
}

#[test]
fn a_record_of_another_package_is_read_built_matched_and_updated() {
    let lib = PackageSource {
        name: "Geo".into(),
        version: None,
        linear: false,
        modules: vec![ModuleFile { path: Vec::new(), file: "Geo/src/Lib.idl".into(), text: format!("{GEOMETRY}\n@pub\nrecord City = {{ name : String, size : Int }}\n") }],
        cfg: Default::default(),
        root: None,
    };
    let compiled = pipeline::compile_package_with(&lib, Deps { all: &[], direct: &[], first_unique: 1 << 20, parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false }, &OPTS);
    assert!(compiled.diagnostics.is_empty(), "{:#?}", diags(&compiled));
    let geo: CompiledPackage = compiled.checked.and_then(|c| c.compiled).expect("compiled");
    let run = |root: &str| {
        let app = PackageSource {
            name: "App".into(),
            version: None,
            linear: false,
            modules: vec![ModuleFile { path: Vec::new(), file: "App/src/Main.idl".into(), text: root.into() }],
            cfg: Default::default(),
            root: None,
        };
        let deps = Deps { all: &[&geo], direct: &[("Geo", &geo)], first_unique: 2 << 20, parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
        let out = pipeline::run_package_with(&app, deps, &OPTS, Vec::new());
        assert!(out.diagnostics.is_empty(), "{root}\n{:#?}", diags(&out));
        match &out.evaluation {
            Some(Evaluation::Value(v)) => v.clone(),
            other => panic!("{root}\nran to {other:?}"),
        }
    };
    // named in full, through the package
    let full = "moved : (p : Geo.Point) -> Geo.Point\nmoved p = { p | x = p.x + 10 }\n\n\
                first : (p : Geo.Point) -> Int\nfirst (Geo.Point { x = a }) = a\n\n\
                (first (moved (Geo.Point { x = 1, y = 2 })), (Geo.make 4).y)\n";
    assert_eq!(run(full), "(11, 5)");
    // or brought in, beside a record of its own with a field of the same name
    let own = "use Geo (City, make)\n\nrecord Street = { name : String }\n\n\
               renamed : (c : City) -> City\nrenamed c = { c | name = \"Rome\" }\n\n\
               ((renamed (City { name = \"Roma\", size = 3 })).name, (Street { name = \"Via\" }).name, (make 1).x)\n";
    assert_eq!(run(own), "(\"Rome\", \"Via\", 1)");
}

#[test]
fn records_with_parameters_may_share_a_field_name() {
    let boxes = "record Box (a : Type) = { item : a }\nrecord Tagged (a : Type) = { item : a, tag : String }\n\n";
    // an update may change what a parameter is, as it may of one record
    let src = format!(
        "{boxes}relabel : (t : Tagged Int) -> Tagged String\nrelabel t = {{ t | item = \"seven\" }}\n\n\
         unbox : (b : Box Int) -> Int\nunbox b = b.item\n\n\
         ((relabel (Tagged {{ item = 7, tag = \"t\" }})).item, unbox (Box {{ item = 3 }}), {{ Box {{ item = 1 }} | item = 2 }})"
    );
    assert_eq!(result(&src), "(\"seven\", 3, Box 2) : (String, Int, Box Int)");
}

/// A visitor, and a tree as what it does to one (the final, Böhm–Berarducci
/// encoding): `walk` is a function of every type `a`.
const WALK: &str = "record Visitor (a : Type) = { leaf : Int -> a, branch : a -> a -> a }\n\n\
                    record Tree = { walk : {a : Type} -> Visitor a -> a }\n\n\
                    leaf : Int -> Tree\nleaf x = Tree { walk = \\v -> v.leaf x }\n\n\
                    branch : Tree -> Tree -> Tree\nbranch l r = Tree { walk = \\v -> v.branch (l.walk v) (r.walk v) }\n\n\
                    sum : Visitor Int\nsum = Visitor { leaf = \\x -> x, branch = \\a b -> a + b }\n\n\
                    has2 : Visitor Bool\nhas2 = Visitor { leaf = \\x -> x == 2, branch = \\a b -> if a then True else b }\n\n\
                    t : Tree\nt = branch (leaf 1) (branch (leaf 2) (leaf 3))\n\n";

#[test]
fn a_record_with_a_field_that_binds_a_type_lives_in_type_1() {
    // as a data type of the same field does, `data Tree : Type 1 = ..`
    assert!(decls(WALK).contains(&"Tree : Type 1".to_string()), "{:?}", decls(WALK));
    assert_eq!(result(&format!("{WALK}(t.walk sum, t.walk has2)")), "(6, True) : (Int, Bool)");
    // bound explicitly, or deeper, in an argument of the field's function
    let explicit = "record Poly = { apply : (a : Type) -> a -> a }\n\n(Poly { apply = \\a x -> x }).apply Int 3";
    assert_eq!(result(explicit), "3 : Int");
    let deeper = "record Both = { both : (f : {a : Type} -> a -> a) -> (Int, Bool) }\n\n\
                  (Both { both = \\f -> (f 1, f True) }).both (\\x -> x)";
    assert_eq!(result(deeper), "(1, True) : (Int, Bool)");
    // so it is no element of what holds types in `Type`
    let listed = rejects(&format!("{WALK}xs : List Tree\nxs = #[t]\n\n1"));
    assert!(listed.iter().any(|e| e.contains("Type 1")), "{listed:#?}");
    // and a record that binds nothing is as small as ever
    assert!(decls("record Fn = { run : Int -> Int }\n").contains(&"Fn : Type".to_string()));
}

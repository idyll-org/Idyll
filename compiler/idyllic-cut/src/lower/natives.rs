//! The natives the runtime has no primitive for, as code of the program's
//! own: `arrayToList`, `arrayFromList` of a list that is not written out,
//! and the mutable arrays. Each is a `def`, generic in the element type the
//! way any Cut function is (a representation variable and its descriptor),
//! made the first time a program uses it, out of the array primitives the
//! runtime does have.
//!
//! A mutable array is the runtime's mutable one, written in place (the
//! `st` primitives): Cut's own arrays are persistent, and a write to one
//! copies it. A read and a write give the array back, as Idyll's types
//! say; freezing and thawing copy it, once.
//!
//! And `stringByteAt`, whose byte the runtime gives as a `u8`: made an
//! `Int`.

use super::*;

impl Lower<'_> {
    /// What a native with no primitive is called as, and its parameters
    /// (its type parameter's descriptor, then what it takes); `None` for a
    /// native that has a primitive, or a type.
    pub(super) fn native_helper(&mut self, n: Native) -> Option<(Symbol, Rc<Vec<Param>>)> {
        let (values, generic): (&[Rep], bool) = match n {
            Native::ArrayToList | Native::ArrayFromList | Native::MArrayLen | Native::MArrayFreeze | Native::MArrayThaw => {
                (&[Rep::Ptr], true)
            }
            Native::MArrayNew => (&[Rep::I64, Rep::Any], true),
            Native::MArrayGet => (&[Rep::Ptr, Rep::I64], true),
            Native::MArrayGetOr => (&[Rep::Any, Rep::Ptr, Rep::I64], true),
            Native::MArraySet => (&[Rep::Ptr, Rep::I64, Rep::Any], true),
            Native::StringByteAt => (&[Rep::Str, Rep::I64], false),
            Native::FfiArgOf => (&[Rep::I64, Rep::I64, Rep::F64, Rep::Str], false),
            Native::FfiAnswerInt | Native::FfiAnswerFloat | Native::FfiAnswerText => (&[Rep::Ptr], false),
            Native::EnvVarOf => (&[Rep::Str, Rep::Str], false),
            Native::ProcessStatus | Native::ProcessStdout | Native::ProcessStderr => (&[Rep::Ptr], false),
            Native::ThreadSpawn | Native::ThunkDelay | Native::ThunkForce | Native::ThunkFix => (&[Rep::Ptr], true),
            _ => return None,
        };
        let desc = generic.then_some(Param::Desc);
        let params: Vec<Param> = desc.into_iter().chain(values.iter().cloned().map(Param::Value)).collect();
        let symbol = Symbol::idyll(&self.package, &format!("#{}", n.name()));
        if self.natives_made.insert(n) {
            self.make_native(n, &symbol)?;
        }
        Some((symbol, Rc::new(params)))
    }

    /// A constructor of the prelude's, by name: its symbol, its data type
    /// declared for the program.
    pub(super) fn prelude_ctor(&mut self, name: &str) -> Option<Symbol> {
        let (u, data) = self
            .ctors
            .iter()
            .find(|(u, c)| c.name == name && self.symbols.get(u).is_some_and(|(p, _)| p == "Prelude"))
            .map(|(u, c)| (*u, c.data))?;
        self.datas.insert(data);
        self.symbol(u)
    }

    /// `Pair([x], m)` given to `k`, the box bound first: `<#tuple(x) | μ̃ b.
    /// <Pair(b, m) | k>>`.
    fn read_answer(&mut self, pair: Symbol, x: Producer, m: &str, k: Consumer) -> Statement {
        let b = self.name("b");
        let answer = Statement::Cut(Producer::Con(pair, vec![Producer::Var(b.clone()), Producer::Var(m.to_string())]), k);
        Statement::Cut(Producer::Tuple(vec![x]), Consumer::MuTilde(Binder { name: b, rep: Rep::Ptr }, Box::new(answer)))
    }

    fn make_native(&mut self, n: Native, symbol: &Symbol) -> Option<()> {
        let (d, a) = (self.name("d"), self.name("a"));
        let elem = Rep::Var(a.clone());
        let k = self.name("k");
        let kv = || Consumer::Var(k.clone());
        let var = |x: &String| Producer::Var(x.clone());
        let bind = |name: &String, rep: Rep, body: Statement| Consumer::MuTilde(Binder { name: name.clone(), rep }, Box::new(body));
        let def = |symbol: &Symbol, params: Vec<Binder>, k: &String, body: Statement| Def {
            symbol: symbol.clone(),
            rep_vars: vec![(a.clone(), d.clone())],
            effect_vars: Vec::new(),
            params: std::iter::once(Binder { name: d.clone(), rep: Rep::Desc }).chain(params).collect(),
            conts: vec![k.clone()],
            row: Some(EffectRow::default()),
            body,
        };
        match n {
            // from the last element back, consing each onto what follows it
            Native::ArrayToList => {
                let (nil, cons) = (self.prelude_ctor("Nil")?, self.prelude_ctor("::")?);
                let go = symbol.child("go");
                let (xs, len, i) = (self.name("xs"), self.name("n"), self.name("i"));
                let body = Statement::Prim(
                    "arrayLen".into(),
                    vec![var(&xs)],
                    vec![bind(&len, Rep::I64, Statement::Prim(
                        "sub".into(),
                        vec![var(&len), Producer::Int(1)],
                        vec![bind(&i, Rep::I64, Statement::Call(go.clone(), vec![var(&d), var(&xs), var(&i), Producer::Con(nil, Vec::new())], vec![kv()]))],
                    ))],
                );
                self.defs.push(def(symbol, vec![Binder { name: xs, rep: Rep::Ptr }], &k, body));
                let (k2, xs, i, acc, e, c, j, u, w) = (
                    self.name("k"), self.name("xs"), self.name("i"), self.name("acc"), self.name("e"), self.name("c"), self.name("j"), self.name("u"), self.name("u"),
                );
                let step = Statement::Prim(
                    "arrayGet".into(),
                    vec![var(&xs), var(&i)],
                    vec![bind(&e, elem.clone(), Statement::Cut(
                        Producer::Con(cons, vec![var(&e), var(&acc)]),
                        bind(&c, Rep::Ptr, Statement::Prim(
                            "sub".into(),
                            vec![var(&i), Producer::Int(1)],
                            vec![bind(&j, Rep::I64, Statement::Call(go.clone(), vec![var(&d), var(&xs), var(&j), var(&c)], vec![Consumer::Var(k2.clone())]))],
                        )),
                    ))],
                );
                let body = Statement::Prim(
                    "lt".into(),
                    vec![var(&i), Producer::Int(0)],
                    vec![bind(&u, Rep::Unit, step), bind(&w, Rep::Unit, Statement::Cut(var(&acc), Consumer::Var(k2.clone())))],
                );
                let params = vec![Binder { name: xs, rep: Rep::Ptr }, Binder { name: i, rep: Rep::I64 }, Binder { name: acc, rep: Rep::Ptr }];
                self.defs.push(def(&go, params, &k2, body));
            }
            // The list counted, then written into a mutable array of that
            // length, made full of its first element, and frozen: each
            // element written once and the array copied once. (Pushed onto
            // a persistent array instead, each push would copy everything
            // before it, on a runtime that does not grow an array in place,
            // which made a long list's conversion quadratic.)
            Native::ArrayFromList => {
                let (nil, cons) = (self.prelude_ctor("Nil")?, self.prelude_ctor("::")?);
                let (count, fill) = (symbol.child("count"), symbol.child("fill"));
                let (list, h, t, len, m) = (self.name("list"), self.name("h"), self.name("t"), self.name("n"), self.name("m"));
                // `[]` for `Nil`; otherwise the array of the length counted,
                // its first element in every place, the rest written from 1
                let start = Statement::Call(
                    count.clone(),
                    vec![var(&d), var(&t), Producer::Int(1)],
                    vec![bind(&len, Rep::I64, Statement::Prim(
                        "stNewArray".into(),
                        vec![var(&len), var(&h)],
                        vec![bind(&m, Rep::Ptr, Statement::Call(fill.clone(), vec![var(&d), var(&m), var(&t), Producer::Int(1)], vec![kv()]))],
                    ))],
                );
                let arms = vec![
                    Arm { ctor: Some(nil.clone()), fields: Vec::new(), body: Statement::Cut(Producer::Array(Vec::new()), kv()) },
                    Arm {
                        ctor: Some(cons.clone()),
                        fields: vec![Binder { name: h, rep: elem.clone() }, Binder { name: t, rep: Rep::Ptr }],
                        body: start,
                    },
                ];
                let body = Statement::Cut(var(&list), Consumer::Case(arms));
                self.defs.push(def(symbol, vec![Binder { name: list, rep: Rep::Ptr }], &k, body));
                // how many elements the list has, added to `n`
                let (k2, l, n2, h, t, more) = (self.name("k"), self.name("l"), self.name("n"), self.name("h"), self.name("t"), self.name("n"));
                let arms = vec![
                    Arm { ctor: Some(nil.clone()), fields: Vec::new(), body: Statement::Cut(var(&n2), Consumer::Var(k2.clone())) },
                    Arm {
                        ctor: Some(cons.clone()),
                        fields: vec![Binder { name: h, rep: elem.clone() }, Binder { name: t.clone(), rep: Rep::Ptr }],
                        body: Statement::Prim(
                            "add".into(),
                            vec![var(&n2), Producer::Int(1)],
                            vec![bind(&more, Rep::I64, Statement::Call(count.clone(), vec![var(&d), var(&t), var(&more)], vec![Consumer::Var(k2.clone())]))],
                        ),
                    },
                ];
                let params = vec![Binder { name: l.clone(), rep: Rep::Ptr }, Binder { name: n2, rep: Rep::I64 }];
                self.defs.push(def(&count, params, &k2, Statement::Cut(var(&l), Consumer::Case(arms))));
                // the list written into `m` from place `i` on, and `m` frozen
                // once it is all written
                let (k3, m, l, i, h, t, u, j) =
                    (self.name("k"), self.name("m"), self.name("l"), self.name("i"), self.name("h"), self.name("t"), self.name("u"), self.name("j"));
                let next = Statement::Prim(
                    "add".into(),
                    vec![var(&i), Producer::Int(1)],
                    vec![bind(&j, Rep::I64, Statement::Call(fill.clone(), vec![var(&d), var(&m), var(&t), var(&j)], vec![Consumer::Var(k3.clone())]))],
                );
                let arms = vec![
                    Arm { ctor: Some(nil), fields: Vec::new(), body: Statement::Prim("stFreeze".into(), vec![var(&m)], vec![Consumer::Var(k3.clone())]) },
                    Arm {
                        ctor: Some(cons),
                        fields: vec![Binder { name: h.clone(), rep: elem.clone() }, Binder { name: t.clone(), rep: Rep::Ptr }],
                        body: Statement::Prim("stSetArray".into(), vec![var(&m), var(&i), var(&h)], vec![bind(&u, Rep::Unit, next)]),
                    },
                ];
                let params = vec![Binder { name: m, rep: Rep::Ptr }, Binder { name: l.clone(), rep: Rep::Ptr }, Binder { name: i, rep: Rep::I64 }];
                self.defs.push(def(&fill, params, &k3, Statement::Cut(var(&l), Consumer::Case(arms))));
            }
            // `n` copies of `x`
            Native::MArrayNew => {
                let (count, x) = (self.name("n"), self.name("x"));
                let body = Statement::Prim("stNewArray".into(), vec![var(&count), var(&x)], vec![kv()]);
                self.defs.push(def(symbol, vec![Binder { name: count, rep: Rep::I64 }, Binder { name: x, rep: elem.clone() }], &k, body));
            }
            // a read gives back the array, with what it read boxed: the
            // prelude's `Pair`, the box the IR's one-element tuple. The box
            // is bound before the pair is made of it, so that the pair is of
            // variables, and is taken apart where it is given, once the Cut
            // back end has put this where it is called.
            Native::MArrayLen => {
                let pair = self.prelude_ctor("Pair")?;
                let (m, len) = (self.name("m"), self.name("n"));
                let answer = self.read_answer(pair, var(&len), &m, kv());
                let body = Statement::Prim("stArrayLen".into(), vec![var(&m)], vec![bind(&len, Rep::I64, answer)]);
                self.defs.push(def(symbol, vec![Binder { name: m, rep: Rep::Ptr }], &k, body));
            }
            Native::MArrayGet => {
                let pair = self.prelude_ctor("Pair")?;
                let (m, i, e) = (self.name("m"), self.name("i"), self.name("e"));
                let answer = self.read_answer(pair, var(&e), &m, kv());
                let body = Statement::Prim("stGetArray".into(), vec![var(&m), var(&i)], vec![bind(&e, elem.clone(), answer)]);
                self.defs.push(def(symbol, vec![Binder { name: m, rep: Rep::Ptr }, Binder { name: i, rep: Rep::I64 }], &k, body));
            }
            // the element, or `d` where the index is not one of the array's:
            // either given to one join point, which makes the answer, so
            // that the answer is made in one place
            Native::MArrayGetOr => {
                let pair = self.prelude_ctor("Pair")?;
                let (x, m, i, j, len) = (self.name("d"), self.name("m"), self.name("i"), self.name("j"), self.name("n"));
                let (below, at, over, e, under) = (self.name("u"), self.name("u"), self.name("u"), self.name("x"), self.name("u"));
                let joined = |p: Producer| Statement::Cut(p, Consumer::Var(j.clone()));
                let read = Statement::Prim(
                    "stGetArray".into(),
                    vec![var(&m), var(&i)],
                    vec![bind(&e, elem.clone(), joined(var(&e)))],
                );
                let within = Statement::Prim(
                    "lt".into(),
                    vec![var(&i), var(&len)],
                    vec![bind(&over, Rep::Unit, joined(var(&x))), bind(&at, Rep::Unit, read)],
                );
                let test = Statement::Prim(
                    "lt".into(),
                    vec![var(&i), Producer::Int(0)],
                    vec![bind(&below, Rep::Unit, within), bind(&under, Rep::Unit, joined(var(&x)))],
                );
                let found = Statement::Prim("stArrayLen".into(), vec![var(&m)], vec![bind(&len, Rep::I64, test)]);
                let v = self.name("v");
                let answer = self.read_answer(pair, var(&v), &m, kv());
                let body = Statement::Cut(Producer::Mu(j.clone(), Box::new(found)), bind(&v, elem.clone(), answer));
                let params = vec![Binder { name: x, rep: elem.clone() }, Binder { name: m, rep: Rep::Ptr }, Binder { name: i, rep: Rep::I64 }];
                self.defs.push(def(symbol, params, &k, body));
            }
            // written in place, and given back
            Native::MArraySet => {
                let (m, i, x, u) = (self.name("m"), self.name("i"), self.name("x"), self.name("u"));
                let body = Statement::Prim(
                    "stSetArray".into(),
                    vec![var(&m), var(&i), var(&x)],
                    vec![bind(&u, Rep::Unit, Statement::Cut(var(&m), kv()))],
                );
                let params = vec![Binder { name: m, rep: Rep::Ptr }, Binder { name: i, rep: Rep::I64 }, Binder { name: x, rep: elem.clone() }];
                self.defs.push(def(symbol, params, &k, body));
            }
            // a copy, under the other type
            Native::MArrayFreeze | Native::MArrayThaw => {
                let m = self.name("m");
                let op = if n == Native::MArrayFreeze { "stFreeze" } else { "stThaw" };
                let body = Statement::Prim(op.into(), vec![var(&m)], vec![kv()]);
                self.defs.push(def(symbol, vec![Binder { name: m, rep: Rep::Ptr }], &k, body));
            }
            Native::StringByteAt => self.make_byte_at(symbol),
            // the runtime's, told first how what the thread answers is held,
            // which nothing else at the spawn says (`docs/CUT.md`)
            Native::ThreadSpawn => {
                let f = self.name("f");
                let body = Statement::Prim("threadSpawn".into(), vec![Producer::Desc(elem.clone()), var(&f)], vec![kv()]);
                self.defs.push(def(symbol, vec![Binder { name: f, rep: Rep::Ptr }], &k, body));
            }
            // a thunk is a cell holding a closure of `()`: the one it was
            // made with until it is forced, and from then on one that gives
            // what that gave (the runtime's cells, `docs/CUT.md`, so no
            // primitive of its own)
            Native::ThunkDelay => {
                let f = self.name("f");
                let body = Statement::Prim("newRef".into(), vec![var(&f)], vec![kv()]);
                self.defs.push(def(symbol, vec![Binder { name: f, rep: Rep::Ptr }], &k, body));
            }
            // a knot: the cell made first, then given a closure of `()` that
            // gives the cell to `f`
            Native::ThunkFix => {
                let (f, t, g, u, w, k2) = (self.name("f"), self.name("t"), self.name("g"), self.name("u"), self.name("u"), self.name("k"));
                let tied = Producer::Cocase(vec![Method {
                    name: "apply".into(),
                    params: vec![Binder { name: w, rep: Rep::Unit }],
                    conts: vec![k2.clone()],
                    row: Some(EffectRow::default()),
                    body: Statement::Cut(var(&f), Consumer::Method("apply".into(), vec![var(&t)], vec![Consumer::Var(k2)])),
                }]);
                let body = Statement::Prim(
                    "newRef".into(),
                    vec![var(&f)],
                    vec![bind(&t, Rep::Ptr, Statement::Cut(
                        tied,
                        bind(&g, Rep::Ptr, Statement::Prim(
                            "setRef".into(),
                            vec![var(&t), var(&g)],
                            vec![bind(&u, Rep::Unit, Statement::Cut(var(&t), kv()))],
                        )),
                    ))],
                );
                self.defs.push(def(symbol, vec![Binder { name: f, rep: Rep::Ptr }], &k, body));
            }
            Native::ThunkForce => {
                let (t, f, v, kept, u, w, k2) = (self.name("t"), self.name("f"), self.name("v"), self.name("kept"), self.name("u"), self.name("u"), self.name("k"));
                let given = Producer::Cocase(vec![Method {
                    name: "apply".into(),
                    params: vec![Binder { name: w, rep: Rep::Unit }],
                    conts: vec![k2.clone()],
                    row: Some(EffectRow::default()),
                    body: Statement::Cut(var(&v), Consumer::Var(k2)),
                }]);
                let keep = Statement::Cut(
                    given,
                    bind(&kept, Rep::Ptr, Statement::Prim(
                        "setRef".into(),
                        vec![var(&t), var(&kept)],
                        vec![bind(&u, Rep::Unit, Statement::Cut(var(&v), kv()))],
                    )),
                );
                let body = Statement::Prim(
                    "getRef".into(),
                    vec![var(&t)],
                    vec![bind(&f, Rep::Ptr, Statement::Cut(
                        var(&f),
                        Consumer::Method("apply".into(), vec![Producer::Unit], vec![bind(&v, elem.clone(), keep)]),
                    ))],
                );
                self.defs.push(def(symbol, vec![Binder { name: t, rep: Rep::Ptr }], &k, body));
            }
            Native::FfiArgOf
            | Native::FfiAnswerInt
            | Native::FfiAnswerFloat
            | Native::FfiAnswerText
            | Native::EnvVarOf
            | Native::ProcessStatus
            | Native::ProcessStdout
            | Native::ProcessStderr => self.make_ffi(n, symbol),
            _ => return None,
        }
        Some(())
    }

    /// `stringByteAt`, which takes no type, and so no descriptor: the
    /// What `Std.Ffi` hands `Process.ffiCall` and is answered with, and
    /// `Std.Process` hands `Process.spawn` and is answered with, which are
    /// the runtime's tuples: a C argument, `(kind, integer, float, text)`,
    /// or a variable, `(name, value)`, made of its parts; and one part of a
    /// C answer, `(integer, float, text)`, or of a program's output,
    /// `(status, stdout, stderr)`, taken out of it.
    fn make_ffi(&mut self, n: Native, symbol: &Symbol) {
        let k = self.name("k");
        // what is made, or what is taken apart and which part is wanted
        let (made, reps, part): (bool, &[Rep], usize) = match n {
            Native::FfiArgOf => (true, &[Rep::I64, Rep::I64, Rep::F64, Rep::Str], 0),
            Native::EnvVarOf => (true, &[Rep::Str, Rep::Str], 0),
            Native::FfiAnswerInt => (false, &[Rep::I64, Rep::F64, Rep::Str], 0),
            Native::FfiAnswerFloat => (false, &[Rep::I64, Rep::F64, Rep::Str], 1),
            Native::FfiAnswerText => (false, &[Rep::I64, Rep::F64, Rep::Str], 2),
            Native::ProcessStatus => (false, &[Rep::I64, Rep::Str, Rep::Str], 0),
            Native::ProcessStdout => (false, &[Rep::I64, Rep::Str, Rep::Str], 1),
            _ => (false, &[Rep::I64, Rep::Str, Rep::Str], 2),
        };
        let names: Vec<String> = reps.iter().map(|_| self.name("x")).collect();
        let fields: Vec<Binder> = names.iter().zip(reps).map(|(name, rep)| Binder { name: name.clone(), rep: rep.clone() }).collect();
        let (params, body) = if made {
            let tuple = Producer::Tuple(names.iter().map(|x| Producer::Var(x.clone())).collect());
            (fields, Statement::Cut(tuple, Consumer::Var(k.clone())))
        } else {
            let t = self.name("t");
            let arm = Arm { ctor: None, fields, body: Statement::Cut(Producer::Var(names[part].clone()), Consumer::Var(k.clone())) };
            (vec![Binder { name: t.clone(), rep: Rep::Ptr }], Statement::Cut(Producer::Var(t), Consumer::Case(vec![arm])))
        };
        self.defs.push(Def {
            symbol: symbol.clone(),
            rep_vars: Vec::new(),
            effect_vars: Vec::new(),
            params,
            conts: vec![k],
            row: Some(EffectRow::default()),
            body,
        });
    }

    /// runtime's byte is a `u8`, made an `Int`.
    fn make_byte_at(&mut self, symbol: &Symbol) {
        let (k, s, i, b) = (self.name("k"), self.name("s"), self.name("i"), self.name("b"));
        let then = Consumer::MuTilde(
            Binder { name: b.clone(), rep: Rep::Word(idyllic_builtins::Width::U8) },
            Box::new(Statement::Prim("toInt".into(), vec![Producer::Var(b)], vec![Consumer::Var(k.clone())])),
        );
        let body = Statement::Prim("stringByteAt".into(), vec![Producer::Var(s.clone()), Producer::Var(i.clone())], vec![then]);
        self.defs.push(Def {
            symbol: symbol.clone(),
            rep_vars: Vec::new(),
            effect_vars: Vec::new(),
            params: vec![Binder { name: s, rep: Rep::Str }, Binder { name: i, rep: Rep::I64 }],
            conts: vec![k],
            row: Some(EffectRow::default()),
            body,
        });
    }
}

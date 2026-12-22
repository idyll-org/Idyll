//! Cut's text read back (see [`crate::print`]): what checks a program of Cut
//! (see [`crate::check`] and [`crate::run`]) can then be given front/'s as
//! well as this compiler's.  It reads what the two compilers write, and says
//! where it stopped if it was given something else.

use super::*;
use idyllic_builtins::Width;

/// A token: a name, a symbol, a literal or punctuation.
#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    /// `idyll:Main/f."#generic1"`
    Symbol(Symbol),
    Int(i64),
    Float(f64),
    Str(String),
    Char(char),
    /// `'a`
    RepVar(String),
    Punct(&'static str),
    End,
}

const PUNCT: [&str; 24] =
    ["μ̃", "μ", "=>", "->", "@many", "@", "#tuple", "(", ")", "{", "}", "[", "]", "<", ">", "|", ";", ",", ":", ".", "=", "!", "/", "-"];

/// The program `text` is, or what is wrong with it and where.
pub fn program(text: &str) -> Result<Program, String> {
    let mut p = Parser { toks: tokens(text)?, at: 0, names: Names::default(), sources: Vec::new() };
    p.program()
}

fn tokens(text: &str) -> Result<Vec<(Tok, usize)>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    while let Some(c) = rest.chars().next() {
        let at = text.len() - rest.len();
        if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if rest.starts_with("--") {
            rest = rest.split_once('\n').map_or("", |(_, r)| r);
            continue;
        }
        if c == '"' {
            let (s, after) = quoted(rest).ok_or_else(|| format!("a string with no end at byte {at}"))?;
            out.push((Tok::Str(s), at));
            rest = after;
            continue;
        }
        if c == '\'' {
            // `'\u{61}'`, or a representation variable
            if let Some(code) = rest.strip_prefix("'\\u{") {
                let (digits, after) = code.split_once("}'").ok_or("a character with no end")?;
                let c = u32::from_str_radix(digits, 16).ok().and_then(char::from_u32).ok_or("no such character")?;
                out.push((Tok::Char(c), at));
                rest = after;
                continue;
            }
            let name: String = rest[1..].chars().take_while(|c| word(*c)).collect();
            rest = &rest[1 + name.len()..];
            out.push((Tok::RepVar(name), at));
            continue;
        }
        let negative = c == '-' && rest[1..].starts_with(|c: char| c.is_ascii_digit() || c == 'i');
        if c.is_ascii_digit() || negative {
            let n = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+')).map_or(rest.len(), |i| i + 1);
            let mut n = n;
            // (an exponent's sign is the number's, and no other is)
            for (i, b) in rest[..n].bytes().enumerate().skip(1) {
                if (b == b'-' || b == b'+') && !matches!(rest.as_bytes()[i - 1], b'e' | b'E') {
                    n = i;
                    break;
                }
            }
            let t = &rest[..n];
            match (t.parse::<i64>(), t.parse::<f64>()) {
                (Ok(n), _) => out.push((Tok::Int(n), at)),
                (_, Ok(x)) => out.push((Tok::Float(x), at)),
                _ => return Err(format!("no number: {t}")),
            }
            rest = &rest[n..];
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let name: String = rest.chars().take_while(|c| word(*c)).collect();
            // a symbol: `idyll:Json@1.2.0/parse."x'"`
            if name == "idyll" && rest[name.len()..].starts_with(':') {
                let (s, after) = symbol(rest).ok_or_else(|| format!("no symbol at byte {at}"))?;
                out.push((Tok::Symbol(s), at));
                rest = after;
                continue;
            }
            rest = &rest[name.len()..];
            out.push((Tok::Ident(name), at));
            continue;
        }
        let p = PUNCT.iter().find(|p| rest.starts_with(**p)).ok_or_else(|| format!("no token: {c:?} at byte {at}"))?;
        out.push((Tok::Punct(p), at));
        rest = &rest[p.len()..];
    }
    out.push((Tok::End, text.len()));
    Ok(out)
}

/// The string `text` starts with, and what is after it.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut cs = text.char_indices().skip(1);
    while let Some((i, c)) = cs.next() {
        match c {
            '"' => return Some((out, &text[i + 1..])),
            '\\' => out.push(match cs.next()?.1 {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                c => c,
            }),
            c => out.push(c),
        }
    }
    None
}

fn symbol(text: &str) -> Option<(Symbol, &str)> {
    let (head, mut rest) = text.split_once('/')?;
    let (lang, package) = head.split_once(':')?;
    let mut path = Vec::new();
    loop {
        if rest.starts_with('"') {
            let (s, after) = quoted(rest)?;
            path.push(s);
            rest = after;
        } else {
            let n = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
            path.push(rest[..n].to_string());
            rest = &rest[n..];
        }
        match rest.strip_prefix('.') {
            Some(after) => rest = after,
            None => break,
        }
    }
    Some((Symbol { lang: lang.into(), package: package.into(), path }, rest))
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    at: usize,
    /// what the source calls the names read so far
    names: Names,
    /// each file a position or a `source` has named, by its place, with
    /// the path a `source` gave it
    sources: Vec<(Symbol, Option<String>)>,
}

type Parsed<T> = Result<T, String>;

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.at].0
    }

    fn next(&mut self) -> Tok {
        let t = self.toks[self.at].0.clone();
        self.at = (self.at + 1).min(self.toks.len() - 1);
        t
    }

    fn wrong<T>(&self, want: &str) -> Parsed<T> {
        Err(format!("expected {want}, not {:?}, at byte {}", self.peek(), self.toks[self.at].1))
    }

    fn is(&self, p: &str) -> bool {
        matches!(self.peek(), Tok::Punct(q) if *q == p)
    }

    fn took(&mut self, p: &str) -> bool {
        let is = self.is(p);
        if is {
            self.next();
        }
        is
    }

    fn punct(&mut self, p: &str) -> Parsed<()> {
        if self.took(p) { Ok(()) } else { self.wrong(p) }
    }

    fn is_word(&self, w: &str) -> bool {
        matches!(self.peek(), Tok::Ident(x) if x == w)
    }

    fn word(&mut self, w: &str) -> Parsed<()> {
        if !self.is_word(w) {
            return self.wrong(w);
        }
        self.next();
        Ok(())
    }

    fn ident(&mut self) -> Parsed<String> {
        match self.peek().clone() {
            Tok::Ident(x) => {
                self.next();
                Ok(x)
            }
            _ => self.wrong("a name"),
        }
    }

    /// A constructor's or an operation's own name.
    fn segment(&mut self) -> Parsed<String> {
        match self.peek().clone() {
            Tok::Str(x) | Tok::Ident(x) => {
                self.next();
                Ok(x)
            }
            _ => self.wrong("a name"),
        }
    }

    fn symbol(&mut self) -> Parsed<Symbol> {
        match self.peek().clone() {
            Tok::Symbol(s) => {
                self.next();
                Ok(s)
            }
            _ => self.wrong("a symbol"),
        }
    }

    fn rep(&mut self) -> Parsed<Rep> {
        let r = match self.peek() {
            Tok::RepVar(a) => Rep::Var(a.clone()),
            Tok::Ident(x) => match x.as_str() {
                "i64" => Rep::I64,
                "f64" => Rep::F64,
                "f32" => Rep::F32,
                "bool" => Rep::Bool,
                "char" => Rep::Char,
                "unit" => Rep::Unit,
                "str" => Rep::Str,
                "ptr" => Rep::Ptr,
                "desc" => Rep::Desc,
                "any" => Rep::Any,
                "i8" => Rep::Word(Width::I8),
                "i16" => Rep::Word(Width::I16),
                "i32" => Rep::Word(Width::I32),
                "u8" => Rep::Word(Width::U8),
                "u16" => Rep::Word(Width::U16),
                "u32" => Rep::Word(Width::U32),
                "u64" => Rep::Word(Width::U64),
                _ => return self.wrong("a representation"),
            },
            _ => return self.wrong("a representation"),
        };
        self.next();
        Ok(r)
    }

    /// `one, one, ..` up to one of `ends`, which is left.
    fn list<T>(&mut self, ends: &[&str], mut one: impl FnMut(&mut Self) -> Parsed<T>) -> Parsed<Vec<T>> {
        let mut out = Vec::new();
        while !ends.iter().any(|e| self.is(e)) {
            out.push(one(self)?);
            if !self.took(",") {
                break;
            }
        }
        Ok(out)
    }

    fn binder(&mut self) -> Parsed<Binder> {
        let name = self.ident()?;
        self.punct(":")?;
        let rep = self.rep()?;
        // `@"count" "Int"`: what the source calls it, and its type
        if self.is("@") && matches!(self.toks.get(self.at + 1), Some((Tok::Str(_), _))) {
            self.next();
            let Tok::Str(shown) = self.next() else { unreachable!() };
            let ty = match self.peek().clone() {
                Tok::Str(ty) => {
                    self.next();
                    ty
                }
                _ => String::new(),
            };
            self.names.binders.insert(name.clone(), Shown { name: shown, ty });
        }
        Ok(Binder { name, rep })
    }

    /// `@"name"` after a declaration's symbol or a method's name: what the
    /// source calls it.
    fn title(&mut self) -> Option<String> {
        if !self.is("@") {
            return None;
        }
        let Some((Tok::Str(name), _)) = self.toks.get(self.at + 1).cloned() else { return None };
        self.next();
        self.next();
        Some(name)
    }

    /// The place among the program's sources of the file `symbol` names.
    fn source_index(&mut self, symbol: Symbol) -> u32 {
        match self.sources.iter().position(|(s, _)| *s == symbol) {
            Some(i) => i as u32,
            None => {
                self.sources.push((symbol, None));
                (self.sources.len() - 1) as u32
            }
        }
    }

    /// `@S:a-b`: bytes `a` to `b` of the file `S` names.
    fn position(&mut self) -> Parsed<Pos> {
        self.punct("@")?;
        let symbol = self.symbol()?;
        self.punct(":")?;
        let offset = |p: &mut Self| match p.next() {
            Tok::Int(n) if (0..=u32::MAX as i64).contains(&n) => Ok(n as u32),
            // (`15-20` reads as two numbers, the second negative)
            _ => {
                p.at -= 1;
                p.wrong("a byte offset")
            }
        };
        let start = offset(self)?;
        let end = match self.peek().clone() {
            Tok::Int(n) if n < 0 && -n <= u32::MAX as i64 => {
                self.next();
                (-n) as u32
            }
            _ => {
                self.punct("-")?;
                offset(self)?
            }
        };
        Ok(Pos { source: self.source_index(symbol), start, end })
    }

    /// `(x: rep, ..; k: ptr, ..)`
    fn params(&mut self) -> Parsed<(Vec<Binder>, Vec<String>)> {
        self.punct("(")?;
        let values = self.list(&[";", ")"], Self::binder)?;
        let conts = if self.took(";") { self.list(&[")"], Self::binder)? } else { Vec::new() };
        self.punct(")")?;
        Ok((values, conts.into_iter().map(|b| b.name).collect()))
    }

    /// ` ! {E, .. | e, ..}`
    fn row(&mut self) -> Parsed<Option<EffectRow>> {
        if !self.took("!") {
            return Ok(None);
        }
        self.punct("{")?;
        let effects = self.list(&["|", "}"], Self::symbol)?;
        let vars = if self.took("|") { self.list(&["}"], Self::ident)? } else { Vec::new() };
        self.punct("}")?;
        Ok(Some(EffectRow { effects, vars }))
    }

    fn program(&mut self) -> Parsed<Program> {
        self.word("cut")?;
        self.next();
        let mut p = Program {
            entry: None,
            answer: Answer::None,
            datas: Vec::new(),
            roles: Vec::new(),
            natives: Vec::new(),
            effects: Vec::new(),
            vals: Vec::new(),
            defs: Vec::new(),
            exports: Vec::new(),
            sources: Vec::new(),
            names: Names::default(),
        };
        while *self.peek() != Tok::End {
            let Tok::Ident(w) = self.peek().clone() else { return self.wrong("a declaration") };
            self.next();
            match w.as_str() {
                "entry" => p.entry = Some(self.symbol()?),
                "answer" => p.answer = if self.ident()? == "str" { Answer::Str } else { Answer::None },
                // `export "c_name" = S -> rep`
                "export" => {
                    let Tok::Str(name) = self.peek().clone() else { return self.wrong("the name C calls it by, in quotes") };
                    self.next();
                    self.punct("=")?;
                    let symbol = self.symbol()?;
                    self.punct("->")?;
                    let result = self.rep()?;
                    p.exports.push(Export { name, symbol, result });
                }
                "data" => p.datas.push(self.data()?),
                "roles" => {
                    self.punct("{")?;
                    while !self.took("}") {
                        // (a role's name may have a hyphen in it)
                        let mut role = self.ident()?;
                        while self.took("-") {
                            role = format!("{role}-{}", self.ident()?);
                        }
                        self.punct("=")?;
                        p.roles.push((role, self.symbol()?));
                    }
                }
                "native" => {
                    self.punct("{")?;
                    while !self.took("}") {
                        let op = self.symbol()?;
                        self.punct("=")?;
                        let effect = self.ident()?;
                        self.punct(".")?;
                        p.natives.push((op, format!("{effect}.{}", self.ident()?)));
                    }
                }
                "effect" => p.effects.push(self.effect()?),
                "val" => {
                    let symbol = self.symbol()?;
                    if let Some(shown) = self.title() {
                        self.names.decls.insert(symbol.clone(), shown);
                    }
                    self.punct(":")?;
                    let rep = self.rep()?;
                    self.punct("=")?;
                    p.vals.push(Val { symbol, rep, body: self.statement()? });
                }
                "def" => p.defs.push(self.def()?),
                // `source S = "path"`
                "source" => {
                    let symbol = self.symbol()?;
                    self.punct("=")?;
                    let Tok::Str(path) = self.next() else { return self.wrong("the file's path, in quotes") };
                    let i = self.source_index(symbol) as usize;
                    match &self.sources[i].1 {
                        Some(other) if *other != path => return Err(format!("`{}` is declared the source `{other}` and `{path}`", self.sources[i].0)),
                        _ => self.sources[i].1 = Some(path),
                    }
                }
                _ => return Err(format!("no declaration: {w}")),
            }
        }
        for (symbol, path) in std::mem::take(&mut self.sources) {
            let Some(path) = path else { return Err(format!("a position is in `{symbol}`, which no `source` declares")) };
            p.sources.push(Source { symbol, path });
        }
        p.names = std::mem::take(&mut self.names);
        Ok(p)
    }

    fn data(&mut self) -> Parsed<DataDecl> {
        let symbol = self.symbol()?;
        let mut rep_vars = Vec::new();
        if self.took("<") {
            rep_vars = self.list(&[">"], |p| match p.next() {
                Tok::RepVar(a) => Ok(a),
                _ => p.wrong("a representation variable"),
            })?;
            self.punct(">")?;
        }
        self.punct("{")?;
        let mut ctors = Vec::new();
        while !self.took("}") {
            let name = self.segment()?;
            let mut fields = Vec::new();
            if self.took("(") {
                fields = self.list(&[")"], Self::rep)?;
                self.punct(")")?;
            }
            ctors.push((name, fields));
            self.took(";");
        }
        Ok(DataDecl { symbol, rep_vars, ctors })
    }

    fn effect(&mut self) -> Parsed<EffectDecl> {
        let symbol = self.symbol()?;
        self.punct("{")?;
        let mut ops = Vec::new();
        while !self.took("}") {
            let many = self.took("@many");
            let name = self.segment()?;
            self.punct("(")?;
            let params = self.list(&[")"], Self::rep)?;
            self.punct(")")?;
            self.punct("->")?;
            ops.push(OpDecl { name, many, params, result: self.rep()? });
            self.took(";");
        }
        Ok(EffectDecl { symbol, ops })
    }

    fn def(&mut self) -> Parsed<Def> {
        let symbol = self.symbol()?;
        if let Some(shown) = self.title() {
            self.names.decls.insert(symbol.clone(), shown);
        }
        let (mut rep_vars, mut effect_vars) = (Vec::new(), Vec::new());
        if self.took("<") {
            while !self.took(">") {
                match self.next() {
                    Tok::RepVar(a) => {
                        self.punct("=")?;
                        rep_vars.push((a, self.ident()?));
                    }
                    Tok::Ident(e) => {
                        self.punct(":")?;
                        effect_vars.push((e, if self.ident()? == "Effect" { Kind::Effect } else { Kind::ManyEffect }));
                    }
                    _ => return self.wrong("a variable"),
                }
                let _ = self.took(",") || self.took(";");
            }
        }
        let (params, conts) = self.params()?;
        let row = self.row()?;
        self.punct("=")?;
        Ok(Def { symbol, rep_vars, effect_vars, params, conts, row, body: self.statement()? })
    }

    /// `(p, ..; c, ..)`
    fn call(&mut self) -> Parsed<(Vec<Producer>, Vec<Consumer>)> {
        self.punct("(")?;
        let args = self.list(&[";", ")"], Self::producer)?;
        let conts = if self.took(";") { self.list(&[")"], Self::consumer)? } else { Vec::new() };
        self.punct(")")?;
        Ok((args, conts))
    }

    fn statement(&mut self) -> Parsed<Statement> {
        if self.is("@") {
            let at = self.position()?;
            return Ok(Statement::At(at, Box::new(self.statement()?)));
        }
        if self.took("<") {
            let p = self.producer()?;
            self.punct("|")?;
            let c = self.consumer()?;
            self.punct(">")?;
            return Ok(Statement::Cut(p, c));
        }
        if let Tok::Symbol(f) = self.peek().clone() {
            self.next();
            let (args, conts) = self.call()?;
            return Ok(Statement::Call(f, args, conts));
        }
        match self.ident()?.as_str() {
            "prim" => {
                let op = self.ident()?;
                let (args, conts) = self.call()?;
                Ok(Statement::Prim(op, args, conts))
            }
            "perform" => {
                let op = self.symbol()?;
                let (args, mut conts) = self.call()?;
                let Some(k) = conts.pop() else { return self.wrong("a continuation") };
                Ok(Statement::Perform(op, args, k))
            }
            "error" => match self.next() {
                Tok::Str(s) => Ok(Statement::Error(s)),
                _ => self.wrong("what went wrong"),
            },
            "let" => {
                let x = self.binder()?;
                self.punct("=")?;
                let p = self.producer()?;
                self.word("in")?;
                Ok(Statement::Let(x, p, Box::new(self.statement()?)))
            }
            "handle" => self.handle(),
            _ => self.wrong("a statement"),
        }
    }

    fn handle(&mut self) -> Parsed<Statement> {
        self.punct("{")?;
        let mut clauses = Vec::new();
        while !self.is_word("return") {
            let op = self.symbol()?;
            let (params, conts) = self.params()?;
            self.punct("=>")?;
            let body = self.statement()?;
            self.took(";");
            let [resumption, cont] = conts.as_slice() else { return self.wrong("a resumption and a continuation") };
            clauses.push(Clause { op, params, resumption: resumption.clone(), cont: cont.clone(), body });
        }
        self.word("return")?;
        let (mut values, mut conts) = self.params()?;
        self.punct("=>")?;
        let ret = self.statement()?;
        self.took(";");
        self.punct("}")?;
        self.word("in")?;
        self.punct("μ")?;
        let body_cont = self.ident()?;
        self.punct(".")?;
        let body = self.statement()?;
        self.punct(";")?;
        let cont = self.consumer()?;
        let (Some(x), Some(k)) = (values.pop(), conts.pop()) else { return self.wrong("what is returned") };
        Ok(Statement::Handle(Box::new(Handle { clauses, ret: (x, k, ret), body_cont, body, cont })))
    }

    fn producer(&mut self) -> Parsed<Producer> {
        if self.took("μ") {
            let k = self.ident()?;
            self.punct(".")?;
            return Ok(Producer::Mu(k, Box::new(self.statement()?)));
        }
        if self.took("[") {
            let items = self.list(&["]"], Self::producer)?;
            self.punct("]")?;
            return Ok(Producer::Array(items));
        }
        if self.took("#tuple") {
            return Ok(Producer::Tuple(self.call()?.0));
        }
        match self.next() {
            Tok::Int(n) => Ok(Producer::Int(n)),
            Tok::Float(x) => Ok(Producer::Float(x)),
            Tok::Str(s) => Ok(Producer::Str(s)),
            Tok::Char(c) => Ok(Producer::Char(c)),
            // (a constructor, or a top-level value: which, the declarations
            // say, see `crate::check`)
            Tok::Symbol(s) => match self.is("(") {
                true => Ok(Producer::Con(s, self.call()?.0)),
                false => Ok(Producer::Val(s)),
            },
            Tok::Ident(x) => match x.as_str() {
                "true" => Ok(Producer::Bool(true)),
                "false" => Ok(Producer::Bool(false)),
                "unit" => Ok(Producer::Unit),
                "inf" => Ok(Producer::Float(f64::INFINITY)),
                "NaN" => Ok(Producer::Float(f64::NAN)),
                "desc" if self.is("(") => {
                    self.punct("(")?;
                    let r = self.rep()?;
                    self.punct(")")?;
                    Ok(Producer::Desc(r))
                }
                "cocase" => {
                    self.punct("{")?;
                    let mut methods = Vec::new();
                    while !self.took("}") {
                        let name = self.ident()?;
                        let shown = self.title();
                        let (params, conts) = self.params()?;
                        if let (Some(shown), Some(k)) = (shown, conts.first()) {
                            self.names.methods.insert(k.clone(), shown);
                        }
                        let row = self.row()?;
                        self.punct("=>")?;
                        methods.push(Method { name, params, conts, row, body: self.statement()? });
                        self.took(";");
                    }
                    Ok(Producer::Cocase(methods))
                }
                _ => Ok(Producer::Var(x)),
            },
            _ => {
                self.at -= 1;
                self.wrong("a value")
            }
        }
    }

    fn consumer(&mut self) -> Parsed<Consumer> {
        if self.took("μ̃") {
            let x = self.binder()?;
            self.punct(".")?;
            return Ok(Consumer::MuTilde(x, Box::new(self.statement()?)));
        }
        let x = self.ident()?;
        if x == "halt" {
            return Ok(Consumer::Halt);
        }
        if x == "case" && self.took("{") {
            let mut arms = Vec::new();
            while !self.took("}") {
                let ctor = if self.took("#tuple") { None } else { Some(self.symbol()?) };
                let mut fields = Vec::new();
                if self.took("(") {
                    fields = self.list(&[")"], Self::binder)?;
                    self.punct(")")?;
                }
                self.punct("=>")?;
                arms.push(Arm { ctor, fields, body: self.statement()? });
                self.took(";");
            }
            return Ok(Consumer::Case(arms));
        }
        if self.is("(") {
            let (args, conts) = self.call()?;
            return Ok(Consumer::Method(x, args, conts));
        }
        Ok(Consumer::Var(x))
    }
}

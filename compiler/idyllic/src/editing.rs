//! **A package as an editor reads it, a part at a time.**
//!
//! An editor asks about the module it has open, again after every edit to
//! it. Analysed whole ([`crate::pipeline::analyse_package`]), every edit is
//! the whole package renamed and checked again: seconds for Std, tens of
//! seconds for a package the size of `IdyllBoot/`. So here a package is read as
//! it is compiled, in parts (see [`crate::parts`]), and what is asked about
//! one module is answered from its part alone, checked against the parts it
//! imports as they were compiled, which [`Memory`] keeps from one analysis
//! to the next. After an edit, only the edited module is parsed again, and
//! only its part checked: the parts it imports have not changed.
//!
//! What is wrong with the whole package ([`diagnose`]) is the same parts,
//! each checked once its inputs have changed, the rest read back; a part
//! at a time, so that an editor can stop in between to answer what it has
//! just been asked.
//!
//! The files keep their places in the sources from one analysis to the
//! next (each module in a slot of its own, see [`SLOT`]), so that what a
//! part said is still where it says after another module grew, and a
//! module whose text did not change is the program it was.
//!
//! Each part names its things in a window of its own, as
//! [`Deps::parallel_parts`] has them: what a part is named does not wait on
//! how big the parts before it came out, so a part that grows renames
//! nothing else.
//!
//! This is what Meadow's language server did with a package's binding
//! groups (`meadow_compiler::focus`): check what the module asked about is
//! made of, and take the rest from what was found before.

use crate::pipeline::{self, Analysis, CompiledPackage, Deps, PackageSource, PartInputs, PART_WINDOW, PRELUDE};
use idyllic_ast::Program;
use idyllic_diagnostics::Diagnostic;
use idyllic_span::SourceMap;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// How far apart the package's modules are in the sources: each module's
/// text starts at a multiple of this, so that a module growing moves no
/// other. (A file bigger than this pushes those after it along, which only
/// costs reading them again.)
pub const SLOT: usize = 1 << 32;

/// What one analysis leaves the next: each module parsed, and each part
/// checked, by what it was made from.
#[derive(Default)]
pub struct Memory {
    /// each module's program, by the module's index, with the fingerprint
    /// of what it was parsed from (see [`parse_key`])
    programs: HashMap<usize, (u64, Rc<Program>, bool)>,
    /// the prelude, parsed where it was
    prelude: Option<(usize, Rc<Program>)>,
    /// each part checked, by its modules' paths (see [`pipeline::part_key`])
    parts: HashMap<String, Kept>,
    /// what the package was read against: its dependencies, by where they are
    against: u64,
    /// how many parts have been checked, in all: what shows which were
    /// read back
    checked: usize,
}

impl Memory {
    /// Forget everything: the package's dependencies changed.
    pub fn clear(&mut self) {
        *self = Memory::default();
    }

    /// How many parts are kept.
    pub fn parts_kept(&self) -> usize {
        self.parts.len()
    }

    /// How many parts the analyses that kept this memory have checked, in
    /// all (rather than read back).
    pub fn parts_checked(&self) -> usize {
        self.checked
    }
}

/// One part, checked.
struct Kept {
    /// the fingerprint of what it was checked from
    key: u64,
    /// with what it embedded: what the parts that import it are keyed by
    embedded_key: u64,
    /// what it compiled to: what the parts that import it are checked
    /// against (even if it did not check, in an editor, so that they say
    /// what they can)
    compiled: Option<Rc<CompiledPackage>>,
    /// what checking it (and running its derives) said
    said: Vec<Diagnostic>,
    /// its tests (see [`Diagnosed::tests`])
    tests: Vec<(idyllic_span::Span, Rc<idyllic_typecheck::core::Core>)>,
}

/// What is wrong with a package, read a part at a time.
pub struct Diagnosed {
    pub diagnostics: Vec<Diagnostic>,
    /// the sources they point into
    pub sources: SourceMap,
    /// each `@test` definition, by where its name is bound, with its type:
    /// what `idyll test` refuses one of if it is not `() -> ()`, though a
    /// package checked as a library is not
    pub tests: Vec<(idyllic_span::Span, Rc<idyllic_typecheck::core::Core>)>,
}

/// The package read once for one analysis: its files lexed at their
/// places, its modules parsed (read back where unchanged), its parts.
struct Read {
    sources: SourceMap,
    diagnostics: Vec<Diagnostic>,
    /// each module's program; none for one that does not parse, whose part
    /// is then not checked (it is read whole for what is asked about it)
    programs: Vec<Option<Rc<Program>>>,
    /// every operator's grouping, as the package read whole has it: what
    /// derives are read with
    whole: idyllic_parser::Fixities,
    visibility: bool,
    prelude: Rc<Program>,
    parts: Vec<crate::parts::Part>,
    fixity_salts: Vec<u64>,
}

/// Read `package` for an analysis, `memory` taken where it holds. `None`
/// when it is not to be read in parts: it is one, its modules clash, or its
/// fixities do not read.
fn read(package: &PackageSource, deps: Deps<'_>, memory: &mut Memory) -> Option<Read> {
    let against = {
        let mut h = std::hash::DefaultHasher::new();
        for p in deps.all {
            (*p as *const CompiledPackage as usize).hash(&mut h);
            p.name.hash(&mut h);
        }
        deps.first_unique.hash(&mut h);
        h.finish()
    };
    if memory.against != against {
        memory.clear();
        memory.against = against;
    }
    let mut diagnostics = Vec::new();
    let mut sources = SourceMap::default();
    let mut files: Vec<pipeline::Lexed> = package
        .modules
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let file = sources.add_at(&m.file, &m.text, i * SLOT);
            pipeline::lexed(&sources, file, &mut diagnostics)
        })
        .collect();
    let prelude_file = sources.add_at("<prelude>", PRELUDE, package.modules.len() * SLOT);
    let prelude_lexed = pipeline::lexed(&sources, prelude_file, &mut diagnostics);
    crate::macros::expand(package, deps, &pipeline::MACRO_OPTIONS, &mut files, &mut sources, &mut diagnostics);
    let paths: Vec<Vec<String>> = package.modules.iter().map(|m| m.path.clone()).collect();
    let texts: Vec<&str> = package.modules.iter().map(|m| m.text.as_str()).collect();
    let parts = crate::parts::parts(&package.name, &paths, &texts);
    if parts.len() < 2 || parts.len() * PART_WINDOW > pipeline::PACKAGE_SLOT {
        return None;
    }
    let before = diagnostics.len();
    let fixity = pipeline::fixities(deps.all, &prelude_lexed, &files, &parts, &mut diagnostics);
    if diagnostics.len() > before {
        return None;
    }
    let fixity_salts: Vec<u64> = fixity.parts.iter().map(pipeline::fixity_salt).collect();
    let part_of: Vec<usize> = (0..files.len()).map(|i| parts.iter().position(|p| p.modules.contains(&i)).unwrap_or(0)).collect();
    let cfg = package.cfg.key();
    let mut programs = Vec::with_capacity(files.len());
    let mut visibility = false;
    for (i, f) in files.iter().enumerate() {
        let key = parse_key(f, fixity_salts[part_of[i]], &cfg);
        let program = match memory.programs.get(&i) {
            Some((k, program, mentions)) if *k == key => Some((program.clone(), *mentions)),
            _ => pipeline::parse(f, &fixity.parts[part_of[i]], &package.cfg, &mut diagnostics).map(|parsed| {
                let mentions = idyllic_rename::package_mentions_visibility(&[&parsed]);
                let parsed = Rc::new(parsed);
                memory.programs.insert(i, (key, parsed.clone(), mentions));
                (parsed, mentions)
            }),
        };
        visibility |= program.as_ref().is_some_and(|p| p.1);
        programs.push(program.map(|p| p.0));
    }
    let asts: Vec<&Program> = programs.iter().flatten().map(|p| &**p).collect();
    if asts.len() == programs.len() && crate::parts::clash(&paths, &asts) {
        return None;
    }
    let prelude_base = sources.file(prelude_file).base;
    let prelude = match &memory.prelude {
        Some((base, p)) if *base == prelude_base => p.clone(),
        _ => {
            let p = Rc::new(pipeline::parse(&prelude_lexed, &fixity.whole, &package.cfg.platform(), &mut diagnostics)?);
            memory.prelude = Some((prelude_base, p.clone()));
            p
        }
    };
    Some(Read { sources, diagnostics, programs, whole: fixity.whole, visibility, prelude, parts, fixity_salts })
}

/// What a module is parsed from: its tokens (where they are, which its
/// spans say), its part's fixities and the `@cfg`s.
fn parse_key(f: &pipeline::Lexed, fixity_salt: u64, cfg: &str) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    f.tokens.hash(&mut h);
    fixity_salt.hash(&mut h);
    cfg.hash(&mut h);
    h.finish()
}

/// The parts `wanted` reach through their imports, `wanted` among them, in
/// order.
fn reached(parts: &[crate::parts::Part], wanted: &[usize]) -> Vec<usize> {
    let mut seen = vec![false; parts.len()];
    let mut stack: Vec<usize> = wanted.to_vec();
    while let Some(k) = stack.pop() {
        if !std::mem::replace(&mut seen[k], true) {
            stack.extend(parts[k].imports.iter().copied());
        }
    }
    (0..parts.len()).filter(|&k| seen[k]).collect()
}

/// A module that is not checked in a run: nothing.
fn nothing() -> Program {
    Program {
        datas: Vec::new(),
        effects: Vec::new(),
        decls: Vec::new(),
        uses: Vec::new(),
        visibility: Vec::new(),
        terminating: Vec::new(),
        judged: Vec::new(),
        tests: Vec::new(),
        exports: Vec::new(),
        extracts: Vec::new(),
        hints: Vec::new(),
        match_patterns: Vec::new(),
        derive_macros: Vec::new(),
        linear: false,
        body: None,
        modules: Vec::new(),
    }
}

/// Where a run is over a package's parts: the key each part reached has,
/// and the programs of those it checks.
struct Run<'r> {
    package: &'r PackageSource,
    read: &'r Read,
    /// where the first part's window starts
    base: usize,
    /// each part's key, once it has been reached, with what it embedded
    keys: Vec<u64>,
    /// the modules' programs as the parts checked are checked, derives run
    /// (those of the parts not checked, nothing), and the sources with the
    /// files derives wrote
    asts: Vec<Program>,
    sources: SourceMap,
    /// which parts' programs are in `asts`
    made: Vec<bool>,
}

/// One part, as a run took it: kept, or checked now.
enum Took {
    Kept,
    Checked(Box<pipeline::PartChecked>),
    /// not checked: a module of it does not parse
    Unread,
}

impl<'r> Run<'r> {
    fn new(package: &'r PackageSource, deps: Deps<'_>, read: &'r Read) -> Run<'r> {
        Run {
            package,
            read,
            base: deps.first_unique.max(idyllic_builtins::FIRST_USER_UNIQUE),
            keys: vec![0; read.parts.len()],
            asts: (0..read.programs.len()).map(|_| nothing()).collect(),
            sources: read.sources.clone(),
            made: vec![false; read.parts.len()],
        }
    }

    fn first(&self, k: usize) -> usize {
        self.base + k * PART_WINDOW
    }

    /// The part `k`'s id and key: what it is kept by. Every part it imports
    /// has been taken already.
    fn key(&self, k: usize) -> (String, u64) {
        pipeline::part_key(self.package, &self.read.parts[k], self.first(k), self.read.visibility, &self.keys, self.read.fixity_salts[k])
    }

    /// Part `k`'s modules' programs, as it is checked: what its derives
    /// write added. What running them said.
    fn make(&mut self, deps: Deps<'_>, k: usize) -> Vec<Diagnostic> {
        if std::mem::replace(&mut self.made[k], true) {
            return Vec::new();
        }
        let modules = &self.read.parts[k].modules;
        let mut asts: Vec<Program> = (0..self.read.programs.len()).map(|_| nothing()).collect();
        for &m in modules {
            asts[m] = self.read.programs[m].as_deref().cloned().unwrap_or_else(nothing);
        }
        let mut said = Vec::new();
        let opts = pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
        // (what they mean is told from the whole package's `use`s)
        let found = if asts.iter().any(crate::derive::has_derives) {
            let none = nothing();
            let whole: Vec<&Program> = self.read.programs.iter().map(|p| p.as_deref().unwrap_or(&none)).collect();
            crate::derive::find(self.package, deps, &whole, &self.read.prelude)
        } else {
            Default::default()
        };
        crate::derive::expand(self.package, deps, &opts, &found, &mut asts, &self.read.whole, &mut self.sources, &mut said);
        for &m in modules {
            self.asts[m] = std::mem::replace(&mut asts[m], nothing());
        }
        said
    }

    /// Take part `k`: read back from `memory` if what it is made from has
    /// not changed (and `fresh` is false), or else checked, against the
    /// parts it imports, and kept. `None` if it named more things than its
    /// window has room for.
    fn take(&mut self, deps: Deps<'_>, memory: &mut Memory, k: usize, fresh: bool) -> Option<Took> {
        let (id, key) = self.key(k);
        if let Some(kept) = memory.parts.get(&id).filter(|kept| !fresh && kept.key == key) {
            self.keys[k] = kept.embedded_key;
            return Some(Took::Kept);
        }
        // (a part with a module that does not parse is not checked: what
        // was last kept of it stands, for those that import it)
        if self.read.parts[k].modules.iter().any(|&m| self.read.programs[m].is_none()) {
            self.keys[k] = key;
            return Some(Took::Unread);
        }
        let imported: Vec<Rc<CompiledPackage>> =
            self.read.parts[k].imports.iter().filter_map(|&j| memory.parts.get(&self.id(j)).and_then(|kept| kept.compiled.clone())).collect();
        let derived = self.make(deps, k);
        let inputs = PartInputs {
            package: self.package,
            asts: &self.asts,
            prelude: &self.read.prelude,
            sources: &self.sources,
            visibility_mentioned: self.read.visibility,
            entry: false,
            debug_info: None,
            // (what an editor lints is the part asked about)
            judge: fresh,
        };
        let direct: Vec<(&str, &idyllic_hir::PackageNames)> = deps.direct.iter().map(|(n, p)| (*n, &p.names)).collect();
        let imported_refs: Vec<&CompiledPackage> = imported.iter().map(|p| &**p).collect();
        let mut done = pipeline::check_part(&inputs, &self.read.parts[k], deps.all, &direct, &imported_refs, self.first(k));
        done.said.splice(0..0, derived);
        if done.end > self.first(k) + PART_WINDOW {
            return None;
        }
        let embedded_key = pipeline::embedded_key(key, &done.embedded);
        self.keys[k] = embedded_key;
        let tests = done
            .module
            .tests
            .iter()
            .filter_map(|&u| {
                let ty = done.checked.compiled.as_ref()?.constants.iter().find(|c| c.unique == u)?.ty.clone();
                let at = done.occurrences.iter().find(|o| o.binds && o.unique == u)?.span;
                Some((at, ty))
            })
            .collect();
        let kept = Kept { key, embedded_key, compiled: done.checked.compiled.clone().map(Rc::new), said: done.said.clone(), tests };
        memory.parts.insert(id, kept);
        memory.checked += 1;
        Some(Took::Checked(Box::new(done)))
    }

    /// The id part `k` is kept by: its modules' paths.
    fn id(&self, k: usize) -> String {
        let part = &self.read.parts[k];
        part.modules.iter().map(|&i| self.package.modules[i].path.join(".")).collect::<Vec<_>>().join("+")
    }
}

/// Module `module` of `package`, renamed and checked with the rest of its
/// part, against what the parts that part imports compiled to: those read
/// back from `memory` where nothing they are made from has changed, and
/// checked (and kept) where it has. What an editor answers about the
/// module from.
pub fn focus(package: &PackageSource, deps: Deps<'_>, memory: &mut Memory, module: usize) -> Focused {
    pipeline::with_std(&package.name, deps, |deps| {
        let Some(read) = read(package, deps, memory) else { return Focused::Whole };
        let Some(p) = read.parts.iter().position(|part| part.modules.contains(&module)) else { return Focused::Whole };
        let need = reached(&read.parts, &[p]);
        let mut run = Run::new(package, deps, &read);
        let mut focused = None;
        for &k in &need {
            match run.take(deps, memory, k, k == p) {
                None => return Focused::Whole,
                Some(Took::Checked(done)) if k == p => focused = Some(done),
                Some(Took::Unread) if k == p => return Focused::Unread,
                _ => {}
            }
        }
        let Some(done) = focused else { return Focused::Whole };
        let imported: Vec<Rc<CompiledPackage>> =
            read.parts[p].imports.iter().filter_map(|&j| memory.parts.get(&run.id(j)).and_then(|kept| kept.compiled.clone())).collect();
        let sources = run.sources;
        let mut diagnostics = read.diagnostics.clone();
        diagnostics.extend(done.said.iter().cloned());
        let done = *done;
        Focused::Part(Analysis {
            diagnostics,
            sources,
            module: done.module,
            spans: done.spans,
            occurrences: done.occurrences,
            checked: Some(done.checked),
            imported,
        })
    })
}

/// What [`focus`] made of a module.
pub enum Focused {
    /// its part, checked
    Part(Analysis),
    /// nothing: a module of its part does not parse as it is
    Unread,
    /// nothing: the package is not to be read in parts (see [`read`]), and
    /// is read whole
    Whole,
}

/// What is wrong with `package`, every part checked whose inputs changed
/// since `memory` kept it, the rest read back: with the sources the
/// diagnostics point into. `stop` is asked before each part is checked,
/// and stops the run if it says so: `Some(None)`, with what was checked
/// kept for the next. `None` if the package is not to be read in parts.
pub fn diagnose(package: &PackageSource, deps: Deps<'_>, memory: &mut Memory, stop: &mut dyn FnMut() -> bool) -> Option<Option<Diagnosed>> {
    pipeline::with_std(&package.name, deps, |deps| {
        let read = read(package, deps, memory)?;
        let all: Vec<usize> = (0..read.parts.len()).collect();
        let mut run = Run::new(package, deps, &read);
        // (which need checking is known only part by part, as each one's
        // key takes in those it imports)
        let mut said = read.diagnostics.clone();
        let mut tests = Vec::new();
        for &k in &all {
            let (id, key) = run.key(k);
            let kept = memory.parts.get(&id).is_some_and(|kept| kept.key == key);
            if !kept && stop() {
                return Some(None);
            }
            if let (Took::Unread, _) | (_, None) = (run.take(deps, memory, k, false)?, memory.parts.get(&id)) {
                continue;
            }
            let kept = memory.parts.get(&id).expect("taken");
            said.extend(kept.said.iter().cloned());
            tests.extend(kept.tests.iter().cloned());
        }
        Some(Some(Diagnosed { diagnostics: said, sources: run.sources, tests }))
    })
}

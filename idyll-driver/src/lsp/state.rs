//! What the server holds: the files the editor has open, as the editor has
//! them, and the packages they are modules of, each read once (its
//! dependencies compiled, as `idyll names` reads one) and analysed again
//! only when one of its files has changed since.
//!
//! A module is answered for from its part of the package alone, checked
//! against the parts it imports as they were last compiled (see
//! [`idyllic::editing`]): after an edit, only the edited module's part is
//! checked again. What spans the package (references, renaming, its
//! symbols) is answered from the package analysed whole, when asked.

use crate::editor::names::{self, Index, Read};
use idyllic::compile_time;
use idyllic::pipeline::Analysis;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// A file the editor has open.
pub struct Doc {
    pub uri: String,
    /// as it is on disk, from the root of the file system
    pub path: PathBuf,
    pub text: String,
}

/// A package's modules analysed, as they were when it was done: whole, or
/// one part of it (see [`State::focused`]).
pub struct Facts {
    pub analysis: Analysis,
    pub index: Index,
    /// what each module binds and uses, once something has asked: what
    /// highlighting, hover and completion are all made from
    names: RefCell<HashMap<usize, Rc<names::Names>>>,
}

impl Facts {
    pub(crate) fn of(read: &Read, analysis: Analysis) -> Facts {
        let index = Index::new(read, &analysis);
        Facts { analysis, index, names: Default::default() }
    }

    /// Every name module `m` binds and uses (see [`names::names_in`]).
    pub fn names(&self, read: &Read, m: usize) -> Rc<names::Names> {
        if let Some(n) = self.names.borrow().get(&m) {
            return n.clone();
        }
        let n = Rc::new(names::names_in(read, &self.analysis, &self.index, m));
        self.names.borrow_mut().insert(m, n.clone());
        n
    }
}

/// A package (or a file read alone), with what is known of it.
pub struct Package {
    pub read: Read,
    /// the analysis of its modules as they are now, whole; none once one
    /// changed
    pub facts: Option<Rc<Facts>>,
    /// each module's part analysed as it is now (see [`State::focused`]);
    /// emptied once a module changes
    pub focused: HashMap<usize, Rc<Facts>>,
    /// what analysing its parts leaves the next analysis (in a cell, for
    /// what an answer analyses of its own: a completion after a pipe)
    pub memory: RefCell<idyllic::editing::Memory>,
    /// whether it is read in parts: false once [`idyllic::editing`] said it
    /// is not, until it is read again
    pub parted: bool,
    /// for each module, the last analysis in which it parsed: what a file
    /// half written is completed from
    pub parsed: HashMap<usize, Rc<Facts>>,
    /// the files a diagnostic was last published for
    pub published: HashSet<PathBuf>,
    /// whether the macros and derives of its modules as they are now have
    /// been run to their end (see [`State::unfinished`])
    pub finished: bool,
}

impl Package {
    /// The module whose file is `path`.
    pub fn module_of(&self, path: &Path) -> Option<usize> {
        self.read.modules.iter().position(|m| m.disk == path)
    }
}

#[derive(Default)]
pub struct State {
    pub docs: HashMap<String, Doc>,
    pub packages: Vec<Option<Package>>,
    /// which package each file read is a module of
    pub of: HashMap<PathBuf, usize>,
    /// files whose diagnostics may have changed, by package
    pub stale: HashSet<usize>,
    /// packages of which a macro or a derive took longer than the editor
    /// waits ([`idyllic::compile_time`]): run to their end while nothing is
    /// asked, and then told of again
    pub unfinished: HashSet<usize>,
    /// files told of that no package any longer has: their diagnostics to clear
    pub cleared: HashSet<PathBuf>,
}

/// A file's path from the root of the file system, as the compiler names its
/// modules.
pub fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

impl State {
    /// The editor opened `uri`, a file holding `text`.
    pub fn open(&mut self, uri: &str, path: PathBuf, text: String) {
        let path = canonical(&path);
        self.docs.insert(uri.to_string(), Doc { uri: uri.to_string(), path: path.clone(), text: text.clone() });
        self.changed(&path, text);
    }

    /// The editor's `uri` holds `text` now.
    pub fn edit(&mut self, uri: &str, text: String) {
        let Some(doc) = self.docs.get_mut(uri) else { return };
        doc.text = text.clone();
        let path = doc.path.clone();
        self.changed(&path, text);
    }

    /// The editor closed `uri`: its module is as it is on disk again.
    pub fn close(&mut self, uri: &str) {
        let Some(doc) = self.docs.remove(uri) else { return };
        if let Ok(text) = std::fs::read_to_string(&doc.path) {
            self.changed(&doc.path, text);
        }
        // a file read alone, no longer open, is forgotten
        if let Some(&p) = self.of.get(&doc.path)
            && let Some(Some(pkg)) = self.packages.get(p)
            && pkg.read.modules.len() == 1
        {
            self.cleared.extend(pkg.published.iter().cloned());
            self.packages[p] = None;
            self.of.remove(&doc.path);
            self.stale.remove(&p);
            self.unfinished.remove(&p);
            compile_time::keep_runs();
        }
    }

    /// The file at `path` holds `text`, in the editor or on disk.
    fn changed(&mut self, path: &Path, text: String) {
        if let Some(&p) = self.of.get(path)
            && let Some(Some(pkg)) = self.packages.get_mut(p)
            && let Some(m) = pkg.module_of(path)
        {
            if pkg.read.modules[m].text != text {
                pkg.read.modules[m].text = text;
                pkg.facts = None;
                pkg.focused.clear();
                pkg.parted = true;
                pkg.finished = false;
            }
            self.stale.insert(p);
        }
    }

    /// A file changed on disk: a module's text, a manifest, a lock file, a
    /// module made or removed. A module the editor does not have open is
    /// read again; anything else, and every package is read again, as it
    /// is asked for.
    pub fn disk_changed(&mut self, path: &Path) {
        let path = canonical(path);
        let open = self.docs.values().any(|d| d.path == path);
        let module = self.of.contains_key(&path);
        if module && path.exists() {
            if !open && let Ok(text) = std::fs::read_to_string(&path) {
                self.changed(&path, text);
            }
            return;
        }
        // (a manifest, a lock, or a module that came or went)
        self.forget();
    }

    /// Every package read again, when next asked for.
    pub fn forget(&mut self) {
        for pkg in self.packages.iter().flatten() {
            self.cleared.extend(pkg.published.iter().cloned());
        }
        self.packages.clear();
        self.of.clear();
        self.stale.clear();
        self.unfinished.clear();
        compile_time::keep_runs();
        let open: Vec<(String, PathBuf)> = self.docs.values().map(|d| (d.uri.clone(), d.path.clone())).collect();
        for (_, path) in open {
            self.package_of(&path);
        }
    }

    /// The package `path` is a module of, read if it has not been.
    pub fn package_of(&mut self, path: &Path) -> Option<(usize, usize)> {
        if let Some(&p) = self.of.get(path)
            && let Some(Some(pkg)) = self.packages.get(p)
            && let Some(m) = pkg.module_of(path)
        {
            return Some((p, m));
        }
        let text = self.docs.values().find(|d| d.path == path).map(|d| d.text.clone());
        // (the packages it depends on are compiled, as a build compiles them)
        let mut read = guarded(|| compile_time::as_built(|| names::read_as(path, text))).ok()?.ok()?;
        // its other modules as the editor has them
        for m in &mut read.modules {
            if let Some(d) = self.docs.values().find(|d| d.path == m.disk) {
                m.text = d.text.clone();
            }
        }
        let p = self.packages.len();
        let m = read.this;
        for module in &read.modules {
            // (a module of a package already read stays that package's)
            self.of.entry(module.disk.clone()).or_insert(p);
        }
        self.of.insert(path.to_path_buf(), p);
        self.packages.push(Some(Package {
            read,
            facts: None,
            focused: HashMap::new(),
            memory: Default::default(),
            parted: true,
            parsed: HashMap::new(),
            published: HashSet::new(),
            finished: false,
        }));
        self.stale.insert(p);
        Some((p, m))
    }

    /// The package `p`, analysed as its modules are now.
    pub fn analysed(&mut self, p: usize) -> Option<(&Package, Rc<Facts>)> {
        let pkg = self.packages.get_mut(p)?.as_mut()?;
        let facts = match &pkg.facts {
            Some(f) => f.clone(),
            None => {
                let read = &pkg.read;
                let facts = Rc::new(guarded(|| Facts::of(read, read.analyse(None, true))).ok()?);
                // (without what a macro has still to write, it is only what
                // this is answered from)
                if compile_time::put_off() {
                    return Some((pkg, facts));
                }
                for m in parsing(pkg) {
                    pkg.parsed.insert(m, facts.clone());
                }
                pkg.facts = Some(facts.clone());
                facts
            }
        };
        Some((pkg, facts))
    }

    /// The facts module `m` of package `p` is answered from: its part
    /// alone, checked against the parts it imports as they were last
    /// compiled; or, if the package is not read in parts, the package
    /// whole. A module that does not parse as it is gets the facts it last
    /// parsed in, if it ever did, rather than any analysis now.
    pub fn focused(&mut self, p: usize, m: usize) -> Option<(&Package, Rc<Facts>)> {
        let pkg = self.packages.get_mut(p)?.as_mut()?;
        if let Some(f) = pkg.focused.get(&m).or(pkg.facts.as_ref()) {
            let f = f.clone();
            return Some((self.packages[p].as_ref()?, f));
        }
        if pkg.parsed.contains_key(&m) && !parses(&pkg.read.modules[m].text) {
            let f = pkg.parsed[&m].clone();
            return Some((self.packages[p].as_ref()?, f));
        }
        if pkg.parted {
            use idyllic::editing::Focused;
            let (read, memory) = (&pkg.read, &pkg.memory);
            match guarded(|| read.focus(&mut memory.borrow_mut(), m, None)) {
                Ok(Focused::Part { analysis, modules }) => {
                    let facts = Rc::new(guarded(|| Facts::of(read, analysis)).ok()?);
                    if compile_time::put_off() {
                        return Some((self.packages[p].as_ref()?, facts));
                    }
                    // (every module of the part parses: it was checked)
                    for m in modules {
                        pkg.parsed.insert(m, facts.clone());
                        pkg.focused.insert(m, facts.clone());
                    }
                    return Some((self.packages[p].as_ref()?, facts));
                }
                // (a module of its part half written: what it last was,
                // if it ever parsed)
                Ok(Focused::Unread) => {
                    if let Some(f) = pkg.parsed.get(&m).cloned() {
                        return Some((self.packages[p].as_ref()?, f));
                    }
                }
                Ok(Focused::Whole) => pkg.parted = false,
                // (what the compiler stopped in is kept from again: the
                // package is analysed whole until it changes)
                Err(_) => {
                    pkg.memory.borrow_mut().clear();
                    pkg.parted = false;
                }
            }
        }
        self.analysed(p)
    }
}

/// The modules of `pkg` that parse as they are now. One whose text is what
/// it was in the last analysis it parsed in parses still, and is not read
/// again: after an edit, that is all but the module edited. The rest (all
/// of them, the first time) are read on as many threads as there are
/// cores, since Std alone is 76 modules and reading them one by one took
/// most of a second. Each thread has the stack the compiler's threads have
/// (`jobs::WORKER_STACK`): reading a module walks it recursively, as deep as
/// it nests, and the parser's limit on that is set for such a stack.
fn parsing(pkg: &Package) -> Vec<usize> {
    let modules = &pkg.read.modules;
    let unchanged = |m: usize| pkg.parsed.get(&m).is_some_and(|then| then.analysis.sources.file(m).text == modules[m].text);
    let (mut known, unknown): (Vec<usize>, Vec<usize>) = (0..modules.len()).partition(|&m| unchanged(m));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(unknown.len()).max(1);
    let chunks: Vec<&[usize]> = unknown.chunks(unknown.len().div_ceil(threads).max(1)).collect();
    std::thread::scope(|scope| {
        let reading: Vec<_> = chunks
            .iter()
            .map(|chunk| {
                std::thread::Builder::new()
                    .stack_size(crate::jobs::WORKER_STACK)
                    .spawn_scoped(scope, move || chunk.iter().copied().filter(|&m| parses(&modules[m].code())).collect::<Vec<usize>>())
            })
            .collect();
        for r in reading {
            // (a module the parser panics on is one that does not parse, as
            // is one no thread could be started to read)
            known.extend(r.ok().and_then(|r| r.join().ok()).unwrap_or_default());
        }
    });
    known
}

/// Whether `text` parses: a file half written does not. (Asked of the
/// file a request is about, for every request: the last few texts asked
/// about are remembered, as reading a long file takes a moment.)
pub fn parses(text: &str) -> bool {
    use std::hash::{Hash, Hasher};
    thread_local! {
        static SEEN: RefCell<Vec<(u64, usize, bool)>> = const { RefCell::new(Vec::new()) };
    }
    let mut h = std::hash::DefaultHasher::new();
    text.hash(&mut h);
    let key = (h.finish(), text.len());
    if let Some(known) = SEEN.with_borrow(|seen| seen.iter().find(|(h, n, _)| (*h, *n) == key).map(|s| s.2)) {
        return known;
    }
    let parses = crate::editor::tree::read("", text).errors.is_empty();
    SEEN.with_borrow_mut(|seen| {
        if seen.len() >= 8 {
            seen.remove(0);
        }
        seen.push((key.0, key.1, parses));
    });
    parses
}

/// `f`'s answer, or the panic it ended in, which the server outlives: a
/// file half written can reach a corner of the compiler nothing else has.
pub fn guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "the compiler stopped".to_string())
    })
}

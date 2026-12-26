//! What the tests share: the renamer's and the checker's facts about a
//! program.

use idyllic::pipeline::{self, Analysis, Deps, ModuleFile, PackageSource};
use idyllic_lint::Facts;
use idyllic_span::Span;
use std::cell::OnceCell;

/// The facts about a program, worked out once a rule asks, as `idyll lint`
/// works them out.
pub struct Checked<'s> {
    src: &'s str,
    analysis: OnceCell<Analysis>,
}

impl<'s> Checked<'s> {
    pub fn new(src: &'s str) -> Checked<'s> {
        Checked { src, analysis: OnceCell::new() }
    }

    fn analysed(&self) -> &Analysis {
        self.analysis.get_or_init(|| {
            let source = PackageSource {
                name: "Main".into(),
                version: None,
                linear: false,
                modules: vec![ModuleFile { path: Vec::new(), file: "Main.idl".into(), text: self.src.to_string() }],
                cfg: Default::default(),
                root: None,
            };
            pipeline::analyse_package(&source, Deps::default(), true)
        })
    }
}

impl Facts for Checked<'_> {
    fn type_at(&self, span: Span) -> Option<String> {
        let analysis = self.analysed();
        let checked = analysis.checked.as_ref()?;
        let base = analysis.sources.file(0).base;
        (0..analysis.spans.len()).find_map(|id| {
            let s = analysis.spans.get(idyllic_hir::NodeId(id))?;
            if s.start != base + span.start || s.end != base + span.end {
                return None;
            }
            let ty = checked.node_types.get(id)?.clone()?.zonked(&checked.meta_solutions);
            (!ty.mentions_error()).then(|| ty.to_string())
        })
    }

    /// Std's names only: all the golden files use.
    fn module_of(&self, span: Span) -> Option<String> {
        let analysis = self.analysed();
        let base = analysis.sources.file(0).base;
        // (an occurrence spans the name's path too)
        let o = analysis.occurrences.iter().find(|o| !o.binds && o.span.start <= base + span.start && o.span.end == base + span.end)?;
        let std = idyllic::stdlib::compiled();
        let name = idyllic::stdlib::NAME;
        std.names.exports.iter().find(|(_, _, u, _)| *u == o.unique).map(|(path, ..)| if path.is_empty() { name.to_string() } else { format!("{name}.{}", path.join(".")) })
    }

    fn grade_unneeded(&self, span: Span) -> Option<bool> {
        let analysis = self.analysed();
        let base = analysis.sources.file(0).base;
        analysis.grade_unneeded(Span::new(base + span.start, base + span.end))
    }

    /// The file's own names and the prelude's, by the checker's catalog;
    /// Std's, by what it compiled.
    fn declared_type(&self, span: Span) -> Option<String> {
        let analysis = self.analysed();
        let checked = analysis.checked.as_ref()?;
        let base = analysis.sources.file(0).base;
        let o = analysis.occurrences.iter().find(|o| !o.binds && o.span.start <= base + span.start && o.span.end == base + span.end)?;
        if let Some(d) = checked.catalog.iter().find(|d| d.unique == Some(o.unique)) {
            return Some(d.ty.to_string());
        }
        idyllic::stdlib::compiled().constants.iter().find(|c| c.unique == o.unique).map(|c| c.ty.to_string())
    }

    /// One file is the whole package, so every use is in it.
    fn uses_in_file(&self, binder: Span) -> Option<Vec<Span>> {
        let analysis = self.analysed();
        let base = analysis.sources.file(0).base;
        let len = binder.end - binder.start;
        let o = analysis.occurrences.iter().find(|o| o.binds && o.span.end == base + binder.end)?;
        let mut all: Vec<Span> = analysis
            .occurrences
            .iter()
            .filter(|x| x.unique == o.unique && x.span.start >= base && x.span.end <= base + self.src.len())
            // (an occurrence spans the name's path too)
            .map(|x| Span::new(x.span.end - base - len, x.span.end - base))
            .collect();
        all.sort_by_key(|s| s.start);
        all.dedup();
        Some(all)
    }
}

//! **The order a module is checked in**: each definition after those it
//! names, and after the instances its searches take, which nothing names.
//!
//! Which those are, only checking says (`TypeCheckResult::ahead`), so a
//! module with an instance written after what needs it is checked twice:
//! once to find that out, and again in an order that has it. In an editor
//! that is at every edit, though an edit changes none of it nearly always.
//! So what was found is kept ([`Found`]), and the next check starts from it.

use idyllic_hir::{BindGroup, Module};
use idyllic_scc as scc;
use idyllic_typecheck::TypeCheckResult;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Definitions and the instances that searches in them took, each by its
/// name ([`names`]), which an edit elsewhere leaves as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found(Vec<(Name, Name)>);

/// A definition's name, with its module, and which of those called that it
/// is: an instance is named by where it is in its file, which is left out,
/// as an edit before it moves it.
type Name = (String, usize);

/// A module checked: as it was put in order, what checking it came to, what
/// to start from the next time, and how many times it was checked.
pub struct Checked {
    pub module: Module,
    pub checked: TypeCheckResult,
    pub found: Option<Found>,
    pub times: usize,
}

/// A renamed module put in dependency order, given what `prepare` says of
/// it, and checked with `check`. If a search there took one of the
/// package's hints before that hint was checked (see the checker's
/// `TypeCheckResult::ahead`), the order missed a dependency, which a search
/// finds where nothing names it: the module is put in order again with
/// those as dependencies, each hint before what needs it (or with it, if
/// they need each other), and checked again, as what was checked first
/// cannot be trusted to end or to run. Only a module whose hints are
/// written after what needs them is checked twice.
///
/// `before` is what the last check of the module found, before an edit: it
/// is put in order with that at once. That check stands if it is as if
/// this module had said so itself: no hint was taken before it was checked,
/// and each dependency it was given is one that a search in it did find.
/// (What a search finds is said of every definition of its group. So an
/// order that puts definitions in a group which would not be in one without
/// it is never started from: it would find what it was given.)
pub fn ordered_and_checked(
    renamed: Module,
    prepare: impl Fn(&mut Module),
    check: impl Fn(&Module) -> TypeCheckResult,
    before: Option<&Found>,
) -> Checked {
    let in_order = |renamed: Module, needs: &[(usize, usize)]| {
        let mut module = scc::scc_module_with(renamed, needs);
        prepare(&mut module);
        let checked = check(&module);
        (module, checked)
    };
    let mut times = 1;
    if let Some(found) = before {
        let needs = uniques(&renamed, found);
        if together(&scc::scc_module_with(renamed.clone(), &needs)) == together(&scc::scc_module(renamed.clone())) {
            let (module, checked) = in_order(renamed.clone(), &needs);
            if checked.ahead.is_empty() && taken(&checked, &needs) {
                return Checked { module, checked, found: Some(found.clone()), times };
            }
            times += 1;
        }
    }
    let (module, checked) = in_order(renamed.clone(), &[]);
    if checked.ahead.is_empty() {
        return Checked { module, checked, found: None, times };
    }
    let needs = checked.ahead;
    let names = names(&renamed);
    let apart = together(&module);
    let (module, checked) = in_order(renamed, &needs);
    let holds = checked.ahead.is_empty() && taken(&checked, &needs) && together(&module) == apart;
    let found = holds
        .then(|| Found(needs.iter().filter_map(|(user, hint)| Some((names.get(user)?.clone(), names.get(hint)?.clone()))).collect()));
    Checked { module, checked, found, times: times + 1 }
}

/// Whether searches took every one of these hints where it says.
fn taken(checked: &TypeCheckResult, needs: &[(usize, usize)]) -> bool {
    let taken: HashSet<&(usize, usize)> = checked.hints_taken.iter().collect();
    needs.iter().all(|need| taken.contains(need))
}

/// The definitions checked together, as they mention each other.
fn together(m: &Module) -> BTreeSet<Vec<usize>> {
    let groups = m.groups.iter().map(|g| {
        let mut group: Vec<usize> = g.binds().iter().filter_map(|b| b.name.unique).collect();
        group.sort_unstable();
        group
    });
    groups.filter(|g| g.len() > 1).collect()
}

/// The name of each definition at the top of a module.
fn names(m: &Module) -> HashMap<usize, Name> {
    let mut uniques: Vec<(usize, &str)> =
        m.groups.iter().flat_map(BindGroup::binds).filter_map(|b| Some((b.name.unique?, b.name.text.as_str()))).collect();
    uniques.sort_unstable();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let named = uniques.into_iter().map(|(u, text)| {
        let text = text.split_once("#instance@").map_or(text, |(path, _)| path);
        let name = format!("{}.{text}", m.qualifiers.get(&u).map_or("", String::as_str));
        let nth = seen.entry(name.clone()).or_default();
        *nth += 1;
        (u, (name, *nth))
    });
    named.collect()
}

/// What was found, of the definitions the module has now.
fn uniques(m: &Module, found: &Found) -> Vec<(usize, usize)> {
    let named: HashMap<Name, usize> = names(m).into_iter().map(|(u, name)| (name, u)).collect();
    found.0.iter().filter_map(|(user, hint)| Some((*named.get(user)?, *named.get(hint)?))).collect()
}

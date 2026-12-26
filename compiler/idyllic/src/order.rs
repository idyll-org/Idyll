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
use std::collections::{BTreeMap, HashMap, HashSet};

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
/// this module had said so itself (see [`holds`]).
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
        let (module, checked) = in_order(renamed.clone(), &needs);
        if holds(&module, &checked, &needs, &scc::scc_module(renamed.clone())) {
            return Checked { module, checked, found: Some(found.clone()), times };
        }
        times += 1;
    }
    let (first, checked) = in_order(renamed.clone(), &[]);
    if checked.ahead.is_empty() {
        return Checked { module: first, checked, found: None, times };
    }
    let needs = checked.ahead;
    let names = names(&renamed);
    let (module, checked) = in_order(renamed, &needs);
    let found = holds(&module, &checked, &needs, &first)
        .then(|| Found(needs.iter().filter_map(|(user, hint)| Some((names.get(user)?.clone(), names.get(hint)?.clone()))).collect()));
    Checked { module, checked, found, times: times + 1 }
}

/// Whether what checking `module` came to stands, put in order with these
/// dependencies: `alone` is the module put in order without them. Every hint
/// was checked before it was taken; and where dependencies put definitions
/// in one group that would be in several, each of those was found by a
/// search, made in that definition. (A dependency that only says which group
/// comes first does no harm if nothing needs it any longer.) A search made
/// in a data type's declaration is one that the definitions it names need,
/// as `Fin`'s, which adds, is of `+`: it is checked after them, and what it
/// finds is said of them.
fn holds(module: &Module, checked: &TypeCheckResult, needs: &[(usize, usize)], alone: &Module) -> bool {
    let together = |m: &Module| -> HashMap<usize, usize> {
        let groups = m.groups.iter().enumerate();
        groups.flat_map(|(i, g)| g.binds().iter().filter_map(|b| b.name.unique).map(move |u| (u, i)).collect::<Vec<_>>()).collect()
    };
    let (now, before) = (together(module), together(alone));
    // the nodes of each thing at the top come after its own, before the next
    // one's; and the groups that need what is taken there
    let binds = alone.groups.iter().flat_map(BindGroup::binds);
    let mut starts: BTreeMap<usize, Vec<usize>> =
        binds.map(|b| (b.id.0, b.name.unique.and_then(|u| before.get(&u)).copied().into_iter().collect())).collect();
    for d in &alone.datas {
        starts.insert(d.id.0, scc::data_uniques(d).iter().filter_map(|u| before.get(u)).copied().collect());
    }
    starts.extend(alone.effects.iter().map(|e| (e.id.0, Vec::new())).chain(alone.natives.iter().map(|n| (n.id.0, Vec::new()))));
    let mut taken: HashSet<(usize, usize)> = HashSet::new();
    for (node, hint) in &checked.hints_taken {
        if let Some((_, groups)) = starts.range(..=node.0).next_back() {
            taken.extend(groups.iter().map(|g| (*g, *hint)));
        }
    }
    let mut joined = needs.iter().filter(|(user, hint)| now.get(user) == now.get(hint));
    checked.ahead.is_empty() && joined.all(|(user, hint)| before.get(user) == before.get(hint) || before.get(user).is_some_and(|g| taken.contains(&(*g, *hint))))
}

/// The name of each definition at the top of a module.
fn names(m: &Module) -> HashMap<usize, Name> {
    let mut uniques: Vec<(usize, &str)> =
        m.groups.iter().flat_map(BindGroup::binds).filter_map(|b| Some((b.name.unique?, b.name.text.as_str()))).collect();
    uniques.sort_unstable();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let named = uniques.into_iter().map(|(u, text)| {
        let text = match text.split_once("#instance@") {
            Some((path, at)) if at.bytes().all(|c| c.is_ascii_digit()) => path,
            _ => text,
        };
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

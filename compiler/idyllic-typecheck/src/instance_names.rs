//! What an instance with no name of its own is called where a name is needed,
//! a symbol a back end is given: `#instance@Trait-Type`, what it is an
//! instance of. The trait and every type in it have their package and their
//! path there (`#instance@App/Area-App/Shapes.Square`), so two instances are
//! called the same only if they are of one trait for one type, which
//! [`Checker::check_instances`](crate::Checker) refuses. Where in its file
//! an instance is says nothing about its name.

use crate::core::{print_linear, Core};
use idyllic_ast::Icit;
use std::rc::Rc;

/// The name of the instance of type `ty` (which is closed), where `path`
/// gives a declared name's package and path.
pub(crate) fn name(ty: &Rc<Core>, path: &dyn Fn(usize) -> Option<String>) -> String {
    let mut head = ty;
    let mut depth = 0;
    while let Core::Pi { icit: Icit::Implicit | Icit::Auto, cod, .. } = &**head {
        head = cod;
        depth += 1;
    }
    // what it is for any of is numbered as it comes, whatever it is called
    let any = std::cell::RefCell::new(Vec::new());
    let head = head.rewrite(0, &|c, inner| match c {
        Core::Opaque(u, x) => Some(Rc::new(Core::Opaque(*u, written(path(*u).unwrap_or_else(|| x.clone()))))),
        Core::Var(i, _) if *i >= inner && i - inner < depth => {
            let mut any = any.borrow_mut();
            let n = any.iter().position(|v| *v == i - inner).unwrap_or_else(|| {
                any.push(i - inner);
                any.len() - 1
            });
            Some(Rc::new(Core::Var(*i, format!("_{n}"))))
        }
        _ => None,
    });
    let mut args = Vec::new();
    let mut of = &head;
    while let Core::App(f, a) = &**of {
        args.push(a);
        of = f;
    }
    // (in a linear module as in any other)
    let linear = print_linear(false);
    let mut name = format!("#instance@{of}");
    for a in args.into_iter().rev() {
        name.push_str(&if stands_alone(a) { format!("-{a}") } else { format!("-({a})") });
    }
    print_linear(linear);
    name
}

/// Whether an argument needs no parentheses for the `-` after it to be seen
/// to end it, as `Int -> Int` does.
fn stands_alone(c: &Core) -> bool {
    match c {
        Core::App(f, _) => stands_alone(f),
        Core::Type(_) | Core::LitTy(_) | Core::Lit(_) | Core::Var(..) | Core::Opaque(..) => true,
        _ => false,
    }
}

/// A path as it goes in a name: in parentheses if it ends in an operator,
/// which may have a `-` in it.
fn written(path: String) -> String {
    let plain = path.chars().last().is_none_or(|c| c.is_alphanumeric() || c == '_' || c == '\'');
    if plain { path } else { format!("({path})") }
}

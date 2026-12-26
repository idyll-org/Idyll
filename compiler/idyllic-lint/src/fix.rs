//! Applying fixes. Every fix goes through the same steps before its result
//! is kept: its edits made, the file read again (a fix that leaves it
//! unreadable is dropped), and set out as `idyll fmt` would, if it was set
//! out before. Whether the package still checks is the caller's to ask
//! (`idyll lint --fix` does), since only it can run the checker.

use idyllic_diagnostics::{Applicability, Diagnostic, Fix};

/// A file with fixes applied.
#[derive(Debug, PartialEq, Eq)]
pub struct Fixed {
    pub text: String,
    /// How many fixes were applied.
    pub applied: usize,
    /// How many were left out because they overlap one applied before them:
    /// running `--fix` again applies them.
    pub overlapping: usize,
}

/// The fix to apply for each diagnostic: its first safe one, or with
/// `unsafe_too` its first of either kind.
pub fn chosen(diagnostics: &[Diagnostic], unsafe_too: bool) -> Vec<&Fix> {
    diagnostics
        .iter()
        .filter_map(|d| d.fixes.iter().find(|f| f.applicability == Applicability::Safe || unsafe_too))
        .collect()
}

/// `text` with `fixes` applied, in the order given, each left out whose
/// edits overlap one already taken.
pub fn apply(text: &str, fixes: &[&Fix]) -> (String, usize, usize) {
    let mut taken: Vec<(usize, usize, &str)> = Vec::new();
    let (mut applied, mut overlapping) = (0, 0);
    for fix in fixes {
        let clashes = |s: usize, e: usize| taken.iter().any(|&(ts, te, _)| s < te.max(ts + 1) && ts < e.max(s + 1));
        let ok = fix.edits.iter().all(|e| e.span.end <= text.len() && !clashes(e.span.start, e.span.end))
            && fix.edits.iter().enumerate().all(|(i, a)| {
                fix.edits[i + 1..].iter().all(|b| !(a.span.start < b.span.end.max(b.span.start + 1) && b.span.start < a.span.end.max(a.span.start + 1)))
            });
        if !ok {
            overlapping += 1;
            continue;
        }
        taken.extend(fix.edits.iter().map(|e| (e.span.start, e.span.end, e.text.as_str())));
        applied += 1;
    }
    taken.sort_by_key(|&(s, e, _)| (s, e));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (s, e, t) in taken {
        out.push_str(&text[at..s]);
        out.push_str(t);
        at = e;
    }
    out.push_str(&text[at..]);
    (out, applied, overlapping)
}

/// `text` with `fixes` applied, read again, and set out if `text` was:
/// or why the result is not kept.
pub fn fixed(text: &str, fixes: &[&Fix]) -> Result<Fixed, String> {
    let (out, applied, overlapping) = apply(text, fixes);
    if applied == 0 {
        return Ok(Fixed { text: text.to_string(), applied, overlapping });
    }
    if let Err(problems) = idyllic_format::tree_of(&out) {
        let why = problems.first().map_or_else(|| "it does not parse".to_string(), |p| p.message.clone());
        return Err(format!("the fixed file can't be read: {why}"));
    }
    let was_set_out = idyllic_format::format(text).is_ok_and(|t| t == text);
    let text = if was_set_out { idyllic_format::format(&out).unwrap_or(out) } else { out };
    Ok(Fixed { text, applied, overlapping })
}

//! Links in a notebook's prose: Markdown's `[text](target)`, drawn
//! underlined, and followed with `g d` (or `Space l d`) when the cursor is
//! on one. A target is a notebook, as a path from the folder of the
//! notebook the link is in (`../hash-maps.lidl`); a course's walkthroughs
//! link to its lessons this way.

use std::ops::Range;
use std::path::{Component, Path, PathBuf};

/// A link on a line of prose: where it is, in characters, from its `[` to
/// its `)`, and where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub at: Range<usize>,
    pub target: String,
}

/// Every link on `line`, in order. A `[` with no `](...)` after its `]` is
/// none, and neither is text in backticks, where a `[` is code.
pub fn links(line: &str) -> Vec<Link> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_code = false;
    while i < chars.len() {
        match chars[i] {
            '`' => in_code = !in_code,
            '[' if !in_code => {
                if let Some(link) = link_from(&chars, i) {
                    i = link.at.end;
                    out.push(link);
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The link whose `[` is at `start`, if one is.
fn link_from(chars: &[char], start: usize) -> Option<Link> {
    // the text: to the `]` that closes this `[`, brackets inside it paired
    let mut depth = 0;
    let mut close = None;
    for (j, c) in chars.iter().enumerate().skip(start) {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = chars[close + 2..].iter().position(|&c| c == ')')? + close + 2;
    let target: String = chars[close + 2..end].iter().collect();
    (!target.is_empty() && !target.contains(char::is_whitespace)).then(|| Link { at: start..end + 1, target })
}

/// The link on `line` the cursor is on, at character `col`.
pub fn link_at(line: &str, col: usize) -> Option<Link> {
    links(line).into_iter().find(|l| l.at.contains(&col))
}

/// Where `target` is, from the notebook at `from`: its folder joined with
/// it, `..` and `.` taken away. `None` for a web address, which is not a
/// notebook.
pub fn resolve(from: &Path, target: &str) -> Option<PathBuf> {
    if target.contains("://") || target.starts_with("mailto:") {
        return None;
    }
    let target = target.split('#').next().unwrap_or(target);
    let joined = from.parent().unwrap_or(Path::new("")).join(target);
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_its_brackets_and_where_it_goes() {
        let line = "Uses: [hash maps](../hash-maps.lidl) and [recursion](../recursion.lidl).";
        let found = links(line);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].target, "../hash-maps.lidl");
        assert_eq!(&line[found[0].at.clone()], "[hash maps](../hash-maps.lidl)");
        assert_eq!(found[1].target, "../recursion.lidl");
    }

    #[test]
    fn brackets_that_are_no_link_are_left_alone() {
        assert!(links("an array `#[1; 2]` and [no link] here").is_empty());
        assert!(links("`[a](b)` is code").is_empty());
        assert!(links("[cut](../off").is_empty(), "a link the line cuts off");
        assert!(links("[spaced](a b)").is_empty());
    }

    #[test]
    fn brackets_inside_a_links_text_are_paired() {
        let found = links("[the `#[x]` case](other.lidl)");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].target, "other.lidl");
    }

    #[test]
    fn the_link_at_the_cursor_is_found_by_character() {
        let line = "é [a](x.lidl) b";
        assert_eq!(link_at(line, 2).map(|l| l.target), Some("x.lidl".to_string()));
        assert_eq!(link_at(line, 12).map(|l| l.target), Some("x.lidl".to_string()));
        assert_eq!(link_at(line, 13), None);
        assert_eq!(link_at(line, 0), None);
    }

    #[test]
    fn a_target_is_found_from_the_notebooks_folder() {
        let from = Path::new("/n/Practice/Solutions/04-two-sum.lidl");
        assert_eq!(resolve(from, "../hash-maps.lidl"), Some(PathBuf::from("/n/Practice/hash-maps.lidl")));
        assert_eq!(resolve(from, "./x.lidl"), Some(PathBuf::from("/n/Practice/Solutions/x.lidl")));
        assert_eq!(resolve(from, "https://idyll.dev"), None);
    }
}

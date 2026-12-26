//! What a file of Idyll is called: a module is named by its file, and a
//! module's name is PascalCase, so its file's is, wherever the file is.

use std::path::Path;

/// Whether `s` is a module's name: PascalCase, as a `use` path segment must
/// be. The rule is the lexer's for an upper-case identifier, less the `'`
/// and `_` it also allows, which are no part of a file name here.
pub fn is_module_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase()) && chars.all(|c| c.is_ascii_alphanumeric())
}

/// The PascalCase spelling of a name, for suggesting a rename: `main` ->
/// `Main`, `my-mod` -> `MyMod`, `httpServer` -> `HttpServer`. None where
/// that would leave out part of it, `Ünï`'s letters, or is no module's name
/// still, `9`.
pub fn pascal_case(s: &str) -> Option<String> {
    let name: String = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut cs = part.chars();
            cs.next().map_or_else(String::new, |c| c.to_ascii_uppercase().to_string() + cs.as_str())
        })
        .collect();
    (s.is_ascii() && is_module_name(&name)).then_some(name)
}

/// Why `file`, given on its own rather than as one of a package's modules,
/// is refused, if it is a `.idl` file not named as a module is. (A
/// literate file, `.lidl`, that is in no package is a document, called what
/// its writer likes.)
pub fn refused(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_string_lossy();
    if file.extension().is_none_or(|e| e != "idl") || is_module_name(&stem) {
        return None;
    }
    let fixed = pascal_case(&stem).map_or_else(|| "a name such as Main.idl".to_string(), |name| format!("{name}.idl"));
    Some(format!("a file of Idyll is a module, and a module's name is PascalCase: rename it to {fixed}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_name_is_pascal_case() {
        for good in ["Main", "Lib", "Vector", "P5", "HttpServer"] {
            assert!(is_module_name(good), "{good}");
        }
        for bad in [
            "main", "prelude", "p5", "my-mod", "My_Mod", "", "5p", "Don't",
        ] {
            assert!(!is_module_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_suggested_name_is_what_someone_would_have_meant() {
        assert_eq!(pascal_case("main").as_deref(), Some("Main"));
        assert_eq!(pascal_case("p5").as_deref(), Some("P5"));
        assert_eq!(pascal_case("my-mod").as_deref(), Some("MyMod"));
        assert_eq!(pascal_case("my_mod").as_deref(), Some("MyMod"));
        assert_eq!(pascal_case("httpServer").as_deref(), Some("HttpServer"));
        for none in ["Ünï", "é", "9", "-", ""] {
            assert_eq!(pascal_case(none), None, "{none}");
        }
    }
}

//! **`--target`**: a build for another system than the one `idyll` runs
//! on -- a phone's, for an app to carry a program, or the library of what
//! it exports (`@export`), as Mira carries a game's scripts. Silo builds
//! for it, as `silo build --target` does; Glade runs on this system only.
//!
//! What it makes goes in the package's `target` directory under the triple
//! (see [`crate::artifacts::built_for_path`]), named as that system names
//! it: `libName.so` for Android, a static `libName.a` for iOS.

use crate::{Backend, Resolved};
use idyllic::runtime;

/// `triple`, if Silo builds for it: one of [`runtime::TARGETS`].
pub fn known(triple: &str) -> Result<&str, String> {
    if runtime::TARGETS.contains(&triple) { Ok(triple) } else { Err(runtime::unknown_target(triple)) }
}

/// How a build for `triple` goes: with Silo, whatever the profile would
/// have run it on, and with no Glade to give way to; but a build someone
/// asked to be Glade's, by a flag or the manifest, is refused.
pub fn for_build(profile: Resolved, triple: &str) -> Result<Resolved, String> {
    known(triple)?;
    if profile.backend == Backend::Glade && profile.backend_named {
        return Err(format!(
            "a build for `{triple}` is Silo's, and this one was asked to be Glade's (by `--glade`, `--backend glade` or `backend = \"glade\"` in `Idyll.toml`): Glade runs on this system only"
        ));
    }
    Ok(Resolved { backend: Backend::Silo, backend_named: true, ..profile })
}

/// Whether a program built for `triple` can run here: only when `triple`
/// is this system's.
pub fn for_run(triple: &str) -> Result<(), String> {
    known(triple)?;
    match runtime::host_target() {
        Some(here) if here == triple => Ok(()),
        here => Err(format!(
            "a program built for `{triple}` cannot run on this system{}: build it with `idyll build --release --target {triple}`, and run it there",
            here.map_or(String::new(), |h| format!(" (`{h}`)"))
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Profile;

    #[test]
    fn a_target_is_silos() {
        let debug = for_build(Resolved::new(Profile::Debug), "aarch64-linux-android").unwrap();
        assert_eq!((debug.backend, debug.backend_named, debug.profile), (Backend::Silo, true, Profile::Debug));
        assert_eq!(debug.fallback(), None);
        let glade = Resolved { backend: Backend::Glade, backend_named: true, ..Resolved::new(Profile::Release) };
        let said = for_build(glade, "aarch64-apple-ios").unwrap_err();
        assert!(said.contains("Glade runs on this system only"), "{said}");
    }

    #[test]
    fn an_unknown_target_is_refused_with_the_known() {
        let said = for_build(Resolved::new(Profile::Release), "arm-linux-androideabi").unwrap_err();
        assert!(said.contains("`aarch64-linux-android`") && said.contains("`x86_64-apple-ios`"), "{said}");
        assert!(for_run("arm-linux-androideabi").is_err());
    }

    #[test]
    fn only_this_systems_build_runs_here() {
        if let Some(here) = runtime::host_target() {
            assert_eq!(for_run(here), Ok(()));
        }
        let said = for_run("aarch64-apple-ios").unwrap_err();
        assert!(said.contains("cannot run on this system"), "{said}");
    }
}

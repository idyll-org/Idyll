//! A run watched (`evaluate_watched`): asked every so many steps whether to
//! go on, and stopped, with why, once it says not to; as what runs while a
//! program is compiled is, for how much memory it takes.

use idyll_eval::{evaluate_watched, EvalError, WATCHED_EVERY};
use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;
use idyllic_world::World;

#[test]
fn a_watched_run_stops_when_its_watch_says() {
    let options = Options { debug: false, style: OutputStyle::PLAIN, live: false };
    let out = pipeline::check("spin : Int -> Int ! Div\nspin n = spin (n + 1)\n\nspin 0\n", &options);
    let checked = out.checked.as_ref().expect("the program checks");
    let mut asked = Vec::new();
    let mut watch = |steps: u64| {
        asked.push(steps);
        (asked.len() == 3).then(|| "it was asked three times".to_string())
    };
    let result = evaluate_watched(checked, u64::MAX, &mut World::captured(), &mut watch);
    assert!(matches!(&result, Some(Err(EvalError::Stopped(why))) if why == "it was asked three times"), "{result:?}");
    assert_eq!(asked, [WATCHED_EVERY - 1, 2 * WATCHED_EVERY - 1, 3 * WATCHED_EVERY - 1]);
}

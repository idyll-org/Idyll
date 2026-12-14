// refr FILE.idl... : writes FILE.cut (the Rust compiler's) and FILE.want (what the reference interpreter says)
use idyll_eval::EvalError;
use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;
use idyllic_world::World;
fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
    for f in files {
        let src = std::fs::read_to_string(&f).unwrap().replace("\r\n", "\n");
        let base = f.trim_end_matches(".idl").to_string();
        let _ = std::fs::remove_file(format!("{base}.cut"));
        let go = std::panic::AssertUnwindSafe(|| {
            let out = pipeline::compile(&src, &opts);
            if out.has_errors() { return format!("ILL {}", out.display("f", &src, OutputStyle::PLAIN)); }
            let Some(checked) = &out.checked else { return "ILL unchecked".into() };
            let mut world = World::captured();
            let r = idyll_eval::evaluate_in(checked, 20_000_000, &mut world);
            let printed = world.into_output();
            let want = match r {
                Some(Ok(o)) => format!("OK {printed}{}", o.answer.filter(|_| !out.ran_main).unwrap_or_default()),
                Some(Err(EvalError::Exited(c))) => format!("EXIT {c} {printed}"),
                Some(Err(e)) => format!("STOP {e:?}\n{printed}"),
                None => "NONE".into(),
            };
            if let Some(mut ch) = pipeline::compile(&src, &opts).checked {
                let t = match idyllic_cut::lower::lower(&mut ch, "Main") { Ok(p) => p.to_string(), Err(w) => format!("(not lowered: {})", w.join("; ")) };
                if t.starts_with("cut 0") {
                    let v = match idyllic_cut::parse::program(&t) {
                        Err(w) => format!("UNREAD {w}"),
                        Ok(c) => { let mut w = idyllic_cut::check::check(&c); w.extend(idyllic_cut::copies::check(&c).into_iter().map(|x| format!("COPY {x}")));
                            if !w.is_empty() { format!("CHECK {}", w.join("; ")) } else {
                            let ran = idyllic_cut::run::run(&c, 3_000_000);
                            std::fs::write(format!("{base}.run"), match &ran { (o, idyllic_cut::run::Outcome::Done(a)) => format!("OK {o}{}", a.clone().unwrap_or_default()), (o, x) => format!("{x:?} {o}") }).unwrap();
                            match ran { (_, idyllic_cut::run::Outcome::Wrong(w)) => format!("WRONG {w}"), _ => String::new() } } } };
                    let _ = std::fs::remove_file(format!("{base}.chk"));
                    if !v.is_empty() { std::fs::write(format!("{base}.chk"), v).unwrap(); }
                }
                std::fs::write(format!("{base}.cut2"), t).unwrap();
            }
            match &out.cut {
                Some(c) => { std::fs::write(format!("{base}.cut"), c).unwrap(); want }
                None => format!("REF {}\n{want}", out.not_lowered.join("; ")),
            }
        });
        let w = std::panic::catch_unwind(go).unwrap_or_else(|e| format!("PANIC {}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()));
        std::fs::write(format!("{base}.want"), w).unwrap();
    }
}

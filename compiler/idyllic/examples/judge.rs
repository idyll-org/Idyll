//! judge FILE..: each program of files split at %%%, its errors.
use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::{OutputStyle, Severity};
fn main() {
    let t = std::thread::Builder::new().stack_size(1 << 30).spawn(|| {
        let mut args: Vec<String> = std::env::args().skip(1).collect();
        let full = args.first().is_some_and(|a| a == "-v");
        if full { args.remove(0); }
        for f in args {
            let text = std::fs::read_to_string(&f).unwrap();
            for (i, p) in text.split("\n%%%\n").enumerate() {
                let t0 = std::time::Instant::now();
                let r = pipeline::check(p, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
                if full { println!("{}", r.display("m", p, OutputStyle::PLAIN)); }
                let out: Vec<String> = r.diagnostics.iter().filter(|d| d.severity == Severity::Error).map(|d| d.message.clone()).collect();
                let secs = t0.elapsed().as_secs_f64();
                println!("{}#{i}\t{}\t{:.2}", f.rsplit('/').next().unwrap(), out.join("; "), secs);
            }
        }
    }).unwrap();
    t.join().unwrap();
}

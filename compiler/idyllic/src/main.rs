use clap::Parser;
use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The Idyll compiler: checks a program, lowers it to Cut, and runs that on
/// Idyll's runtimes (`glade`, `silo`): Glade, or Silo for native code.  The
/// REPL is the `idyll` command, in idyll-driver/.
#[derive(Parser, Debug)]
#[command(name = "idyllic", version, about)]
struct Cli {
    /// The program: a source file, or a package's directory (with `src/`,
    /// and optionally an `Idyll.toml`).
    file: PathBuf,

    /// Dump the HIR (after renaming and the SCC pass).
    #[arg(long)]
    debug: bool,

    /// Never colour output (the NO_COLOR environment variable also works).
    #[arg(long)]
    no_color: bool,

    /// Draw diagnostics with ASCII instead of box-drawing characters.
    #[arg(long)]
    ascii: bool,

    /// Print the Cut the program is lowered to, before its result.
    #[arg(long)]
    cut: bool,

    /// Build the program to be debugged: its Cut says where each step of
    /// it was written, and what the source calls its names (see `--cut`).
    /// It runs as it would without.
    #[arg(long)]
    debug_info: bool,

    /// Run it as native code, built by Silo, rather than on Glade.
    #[arg(long)]
    release: bool,

    /// Build the program into a native executable, with Silo, and write it
    /// here, rather than run it; or, for a program of `@export` functions,
    /// into a library of them that C calls.
    #[arg(short, long, value_name = "EXE")]
    output: Option<PathBuf>,

    /// Make C of the package's `@extract` functions (`Std.Low`'s fragment,
    /// docs/LOW.md), and write it into this directory: `<name>.c`, `<name>.h`,
    /// `lib<name>.so` (built with `cc`, or `$CC`; see `--library`) and the
    /// Idyll binding of it, `<Name>C.idl`.
    #[arg(long, value_name = "DIR")]
    extract: Option<PathBuf>,

    /// With `--extract`, the libraries to build the C into, in place of the
    /// shared one: any of `shared`, `static` (`lib<name>.a`, to be linked
    /// into another program, whose only global names are the marked
    /// functions') and `lto` (`lib<name>-lto.a`, LLVM bitcode built by
    /// clang with `-flto=thin`, for a link with `-flto`), by commas.
    #[arg(long, value_name = "KIND", value_enum, value_delimiter = ',', requires = "extract")]
    library: Vec<LibraryKind>,

    /// With `--extract`, what every marked function's C name begins with,
    /// so that the C links into a program with names of its own like them.
    #[arg(long, value_name = "PREFIX", requires = "extract")]
    symbol_prefix: Option<String>,

    /// Make every unannotated binder linear, `[1]`, as if each module said
    /// `@linear`; otherwise it is unrestricted, `[]`.
    #[arg(long)]
    linear: bool,

    /// Arguments for the program, after `--`: what its `args ()` gives it.
    #[arg(last = true)]
    args: Vec<String>,
}

/// A library `--extract` builds the C into: [`idyllic::extract::Library`].
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum LibraryKind {
    Shared,
    Static,
    Lto,
}

impl LibraryKind {
    fn library(self) -> idyllic::extract::Library {
        match self {
            LibraryKind::Shared => idyllic::extract::Library::Shared,
            LibraryKind::Static => idyllic::extract::Library::Static,
            LibraryKind::Lto => idyllic::extract::Library::Lto,
        }
    }
}

/// The stack the whole command runs on, as the `idyll` command's: the
/// compiler walks a program's structure recursively, and a main thread's
/// stack is 8 MB at most (1 MB on Windows).
const STACK: usize = 256 << 20;

fn main() -> ExitCode {
    let run = std::thread::Builder::new().name("idyllic".into()).stack_size(STACK).spawn(command).expect("the main thread starts");
    // A panic has said what it was already; the exit status is Rust's own.
    run.join().unwrap_or(ExitCode::from(101))
}

fn command() -> ExitCode {
    let cli = Cli::parse();
    if let Some(home) = idyllic::stdlib::home() {
        idyllic::stdlib::keep_in(&home.join("cache"));
    }
    let mut style = OutputStyle::detect();
    style.color &= !cli.no_color;
    style.unicode &= !cli.ascii;
    let opts = Options { debug: cli.debug, style, live: true };

    if let Some(dir) = &cli.extract {
        extract_file(&cli.file, dir, &opts, &cli)
    } else if cli.output.is_some() {
        compile_file(&cli.file, &opts, &cli)
    } else {
        check_file(&cli.file, &opts, &cli)
    }
}

/// The package at `path`: a directory's, or one file's, which is a package
/// of one module named after it.
fn load(path: &Path, linear: bool) -> Result<pipeline::PackageSource, String> {
    let mut package = if path.is_dir() {
        pipeline::load_package(path)?
    } else {
        if let Some(why) = idyllic::naming::refused(path) {
            return Err(format!("{}: {why}", path.display()));
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let name = path.file_stem().map_or("Main".into(), |s| s.to_string_lossy().into_owned());
        // (a file is no standard library, whatever it is called: only Std
        // may declare natives)
        let name = if name == idyllic::stdlib::NAME { "Main".to_string() } else { name };
        pipeline::PackageSource::single(&name, &path.display().to_string(), &text)
    };
    package.linear = linear;
    Ok(package)
}

/// With `--debug-info`, the directory the program's files are named from:
/// a package's own, or a lone file's.
fn debug_dir(path: &Path, cli: &Cli) -> Option<PathBuf> {
    if !cli.debug_info {
        return None;
    }
    let dir = if path.is_dir() { path.to_path_buf() } else { path.parent().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| PathBuf::from("."), Path::to_path_buf) };
    Some(dir)
}

fn extract_file(path: &Path, dir: &Path, opts: &Options, cli: &Cli) -> ExitCode {
    let package = match load(path, cli.linear) {
        Ok(package) => package,
        Err(why) => {
            eprintln!("error: {why}");
            return ExitCode::FAILURE;
        }
    };
    let config = idyllic_extract::Config { prefix: cli.symbol_prefix.clone().unwrap_or_default() };
    let libraries: Vec<_> = if cli.library.is_empty() { vec![idyllic::extract::Library::Shared] } else { cli.library.iter().map(|l| l.library()).collect() };
    let made = idyllic::pipeline::extract_package_with(&package, opts, &config)
        .and_then(|x| idyllic::extract::write_as(&package.name, &x, dir, &libraries).map_err(|why| format!("error: {why}\n")));
    match made {
        Ok(files) => {
            for f in files {
                println!("{}", f.display());
            }
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprint!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn compile_file(path: &Path, opts: &Options, cli: &Cli) -> ExitCode {
    let linear = cli.linear;
    let package = match load(path, linear) {
        Ok(package) => package,
        Err(why) => {
            eprintln!("error: {why}");
            return ExitCode::FAILURE;
        }
    };
    let out = match debug_dir(path, cli) {
        Some(dir) => pipeline::compile_debuggable(&package, &dir, opts),
        None => pipeline::compile_package(&package, opts),
    };
    eprint!("{}", idyllic_diagnostics::render_map(&out.diagnostics, &out.sources, opts.style));
    let fail = |why: String| {
        eprintln!("error: {why}");
        ExitCode::FAILURE
    };
    if out.has_errors() {
        return ExitCode::FAILURE;
    }
    let Some(cut) = &out.cut else {
        let why = if out.not_lowered.is_empty() { "the program only declares".to_string() } else { out.not_lowered.join("; ") };
        return fail(format!("there is nothing to compile: {why}"));
    };
    if cli.cut {
        println!("{cut}\n");
    }

    let Some(exe) = &cli.output else { return ExitCode::SUCCESS };
    let dir = match idyllic::runtime::private_dir("idyllic") {
        Ok(dir) => dir,
        Err(e) => return fail(format!("cannot make a directory to build in: {e}")),
    };
    let name = exe.file_stem().map_or("program".into(), |s| s.to_string_lossy().into_owned());
    let built = idyllic::runtime::build(cut, idyllic::runtime::Runtime::Silo, &dir, &name)
        .and_then(|made| std::fs::copy(&made, exe).map(|_| ()).map_err(|e| format!("cannot write {}: {e}", exe.display())));
    let _ = std::fs::remove_dir_all(&dir);
    match built {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => fail(why),
    }
}

fn check_file(path: &Path, opts: &Options, cli: &Cli) -> ExitCode {
    let package = match load(path, cli.linear) {
        Ok(package) => package,
        Err(why) => {
            eprintln!("error: {why}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = if cli.release { idyllic::runtime::Runtime::Silo } else { idyllic::runtime::Runtime::Glade };
    let out = match debug_dir(path, cli) {
        Some(dir) => pipeline::run_debuggable(&package, &dir, opts, cli.args.clone(), runtime),
        None => pipeline::run_package_on(&package, opts, cli.args.clone(), runtime),
    };
    if let Some(report) = out.cut_report().filter(|_| cli.cut) {
        print!("{report}");
    }
    // (a `main` that printed nothing shows nothing)
    let root = &package.modules[0];
    let shown = out.display(&root.file, &root.text, opts.style);
    if !shown.is_empty() {
        println!("{shown}");
    }
    match &out.evaluation {
        _ if out.has_errors() => ExitCode::FAILURE,
        // what the program asked for
        Some(pipeline::Evaluation::Exited(code)) => ExitCode::from(*code as u8),
        Some(pipeline::Evaluation::Stopped(_) | pipeline::Evaluation::Failed(_)) => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

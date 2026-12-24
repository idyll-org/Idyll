fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    for f in std::env::args().skip(2) {
        let text = std::fs::read_to_string(&f).unwrap();
        let formatted = idyllic_format::format(&text).unwrap_or_else(|_| "(error)".into());
        let name = f.replace('/', "_");
        std::fs::write(out.join(name), formatted).unwrap();
    }
}

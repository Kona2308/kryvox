//! Packt die fertige kryvox.exe in das Installationsprogramm.
use std::io::Write;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?).join("../..");
    let exe = root.join("target/release/kryvox.exe");
    println!("cargo:rerun-if-changed={}", exe.display());
    println!("cargo:rerun-if-changed={}", root.join("assets/kryvox.ico").display());
    let out = PathBuf::from(std::env::var("OUT_DIR")?).join("kryvox.gz");
    // Ohne gebaute Release-Datei entsteht ein leeres Paket, das Setup meldet das beim Start.
    let data = std::fs::read(&exe).unwrap_or_default();
    if data.is_empty() {
        println!("cargo:warning=target/release/kryvox.exe fehlt. Zuerst `cargo build --release` ausführen.");
    }
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&data)?;
    std::fs::write(out, z.finish()?)?;
    let mut r = winresource::WindowsResource::new();
    r.set_icon(&root.join("assets/kryvox.ico").to_string_lossy());
    r.set_manifest_file(&root.join("assets/kryvox.manifest").to_string_lossy());
    r.set_language(0x0407);
    r.set("ProductName", "Kryvox");
    r.set("FileDescription", "Kryvox Setup");
    r.set("LegalCopyright", "Kryvox");
    r.compile()?;
    Ok(())
}

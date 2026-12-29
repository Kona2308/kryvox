fn main() {
    println!("cargo:rerun-if-changed=assets/kryvox.ico");
    println!("cargo:rerun-if-changed=assets/kryvox.manifest");
    if std::path::Path::new("assets/kryvox.ico").exists() {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/kryvox.ico");
        r.set_manifest_file("assets/kryvox.manifest");
        r.set_language(0x0407);
        r.set("ProductName", "Kryvox");
        r.set("FileDescription", "Kryvox");
        r.set("LegalCopyright", "Kryvox");
        if let Err(e) = r.compile() {
            println!("cargo:warning=Icon konnte nicht eingebettet werden: {e}");
            std::process::exit(1);
        }
    }
}

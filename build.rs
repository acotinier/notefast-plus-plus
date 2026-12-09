// Icône et informations de version de l'exe (Explorateur, barre des tâches).
fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "Notefast++")
            .set("FileDescription", "Notefast++")
            .set("CompanyName", "Alexis (acotinier)")
            .set("LegalCopyright", "© 2026 Alexis (acotinier). MIT License.")
            .set("OriginalFilename", "notefast.exe")
            .set("InternalName", "notefast");
        res.compile()?;
    }
    Ok(())
}

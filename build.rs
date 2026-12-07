fn main() -> std::io::Result<()> {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = "assets/mermaid-editor.ico";
        println!("cargo:rerun-if-changed={icon}");
        for name in ["CROSS_COMPILE", "WINDRES", "AR", "RC_PATH"] {
            println!("cargo:rerun-if-env-changed={name}");
        }
        winresource::WindowsResource::new()
            .set_icon(icon)
            .set("ProductName", "Mermaid Editor")
            .set("FileDescription", "Mermaid Editor")
            .compile_for("mermaid-editor")?;
    }
    Ok(())
}

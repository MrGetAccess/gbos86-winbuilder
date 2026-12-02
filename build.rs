fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icon.ico");
        res.set("ProductName", "gbOS86 Windows Image Builder");
        res.set("FileDescription", "Automated local builder for bootable gbOS86 USB images");
        res.compile().expect("Failed to embed Windows icon resource");
    }
}
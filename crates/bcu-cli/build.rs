fn main() {
    println!("cargo:rerun-if-changed=../../assets/bcu.ico");
    println!("cargo:rerun-if-changed=../../assets/bcu.exe.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    #[cfg(windows)]
    embed_resources();
}

#[cfg(windows)]
fn embed_resources() {
    winresource::WindowsResource::new()
        .set_icon("../../assets/bcu.ico")
        .set_manifest_file("../../assets/bcu.exe.manifest")
        .set("ProductName", "Bulk Crap Uninstaller")
        .set("FileDescription", "Bulk Crap Uninstaller CLI")
        .set("CompanyName", "bcu-rs contributors")
        .set("LegalCopyright", "Copyright (c) 2026 bcu-rs contributors")
        .set("OriginalFilename", "bcu-cli.exe")
        .compile()
        .expect("compile Windows resources");
}

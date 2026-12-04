fn main() {
    // The icon for the taskbar, Start menu and Explorer (scripts/make-icon.py draws it).
    // Manifest: ask for admin (UAC prompt) since ETW network capture needs it.
    println!("cargo:rerun-if-changed=playscope.ico");
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();
    // Raven's accessibility code needs the COM interface IDs; its binding doesn't list this for MinGW.
    println!("cargo:rustc-link-arg=-luuid");
}

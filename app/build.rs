fn main() {
    // Manifest: ask for admin (UAC prompt) since ETW network capture needs it.
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();
    // Raven's accessibility code needs the COM interface IDs; its binding doesn't list this for MinGW.
    println!("cargo:rustc-link-arg=-luuid");
}

fn main() {
    println!("cargo:rerun-if-changed=window.manifest");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        embed_resource::compile("window.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}

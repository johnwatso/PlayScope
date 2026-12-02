fn main() {
    println!("cargo:rerun-if-changed=src/amd_tuning.cpp");
    println!("cargo:rerun-if-changed=vendor/adlx");
    cc::Build::new().cpp(true).cpp_link_stdlib(None)
        .flag_if_supported("-std=c++11").flag_if_supported("-fno-exceptions")
        .flag_if_supported("-fno-rtti").flag_if_supported("-Wno-attributes")
        .flag_if_supported("-Wno-overloaded-virtual").flag_if_supported("-Wno-cast-function-type")
        .include("vendor/adlx")
        .file("src/amd_tuning.cpp").compile("playscope_amd");
    // Manifest: ask for admin (UAC prompt) since ETW network capture needs it.
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();
    // Raven's accessibility code needs the COM interface IDs; its binding doesn't list this for MinGW.
    println!("cargo:rustc-link-arg=-luuid");
}

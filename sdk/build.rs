fn main() {
    // Compile protobuf definitions
    std::env::set_var("PROTOC", protoc_bin_vendored::protoc_bin_path().unwrap());
    tonic_build::compile_protos("zerobus_service.proto")
        .unwrap_or_else(|e| panic!("Failed to compile protos {:?}", e));

    // Generate C header if FFI feature is enabled
    #[cfg(feature = "ffi")]
    generate_c_header();
}

#[cfg(feature = "ffi")]
fn generate_c_header() {
    let crate_dir = std::env::var("CARGO_MANIFEST_DIR")
        .expect("CARGO_MANIFEST_DIR not set");

    // Generate header in the SDK directory for distribution
    let output_file = std::path::PathBuf::from(&crate_dir)
        .join("zerobus_bridge.h");

    println!("cargo:warning=Generating C header at: {}", output_file.display());

    cbindgen::Builder::new()
        .with_crate(&crate_dir)
        .with_language(cbindgen::Language::C)
        .with_include_guard("ZEROBUS_BRIDGE_H")
        .with_documentation(true)
        .with_cpp_compat(true)
        .with_pragma_once(true)
        .generate()
        .expect("Unable to generate C bindings")
        .write_to_file(&output_file);

    println!("cargo:warning=C header generated successfully");
}

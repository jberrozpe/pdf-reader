use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let src_lib = manifest_dir
        .join("jniLibs")
        .join("arm64-v8a")
        .join("libpdfium.so");
    println!("cargo:rerun-if-changed={}", src_lib.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dst_lib = out_dir.join("libpdfium.so");
    fs::copy(&src_lib, &dst_lib).expect("No se pudo copiar libpdfium.so a OUT_DIR");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=dylib=pdfium");
}

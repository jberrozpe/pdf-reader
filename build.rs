use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();

        for ver in versions {
            let candidate = ver.join("x64").join("rc.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }

    None
}

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon_path = manifest_dir.join("assets").join("icon.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());

    if !icon_path.exists() {
        panic!("No se encontró el archivo de icono: {}", icon_path.display());
    }

    let rc_exe = find_rc_exe().expect("No se encontró rc.exe en PATH ni en Windows Kits 10");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_file = out_dir.join("icon.rc");
    let res_file = out_dir.join("icon.res");

    let icon_escaped = icon_path.to_string_lossy().replace('\\', "\\\\");
    fs::write(&rc_file, format!("1 ICON \"{}\"\n", icon_escaped))
        .expect("No se pudo escribir icon.rc");

    let status = Command::new(&rc_exe)
        .args([
            "/nologo",
            "/fo",
            res_file.to_str().unwrap(),
            rc_file.to_str().unwrap(),
        ])
        .status()
        .expect("Error al ejecutar rc.exe");

    assert!(status.success(), "rc.exe falló con estado: {status}");
    println!("cargo:rustc-link-arg-bins={}", res_file.display());
}

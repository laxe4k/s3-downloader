use std::{
    env,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn find_rc() -> Option<PathBuf> {
    let sdk = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => return None,
    };
    let mut candidates = fs::read_dir(sdk).ok()?.filter_map(Result::ok)
        .map(|entry| entry.path().join(arch).join("rc.exe"))
        .filter(|path| path.is_file())
        .collect::<Vec<_>>();
    candidates.sort();
    candidates.pop()
}

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=Windows SDK rc.exe introuvable : icône du .exe non intégrée");
        return;
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR absent"));
    let res_file = out.join("app-icon.res");
    let status = Command::new(rc).current_dir("assets").arg("/nologo")
        .arg(format!("/fo{}", res_file.display())).arg("app-icon.rc")
        .status().expect("Lancement de rc.exe impossible");
    assert!(status.success(), "Compilation de l’icône Windows échouée");
    println!("cargo:rustc-link-arg={}", res_file.display());
}

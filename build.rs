//! What the programs need besides their code: on Windows the icon, the name and what the
//! program says about itself, on Linux a function that is found from outside.

use std::env;
use std::path::Path;
use std::process::Command;

const FOLDER: &str = "packaging/windows";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={FOLDER}/browai.rc");
    println!("cargo::rerun-if-changed={FOLDER}/browai.manifest");
    println!("cargo::rerun-if-changed=brand/app-icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        // The engine is to find this function here before the one of GDK, see `touch.rs`.
        for kind in ["bins", "tests"] {
            println!(
                "cargo::rustc-link-arg-{kind}=-Wl,--export-dynamic-symbol=gdk_seat_get_capabilities"
            );
        }
    }
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let folder = env::var_os("OUT_DIR").expect("cargo names a folder for what is built");
    let object = Path::new(&folder).join("browai.res.o");
    let part = |name| env::var(name).expect("cargo names the version");
    let (major, minor, patch) = (
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH"),
    );
    // Its name when it is not on Windows itself.
    let tools = ["x86_64-w64-mingw32-windres", "windres"];
    let is_built = tools.iter().any(|tool| {
        let made = Command::new(tool)
            .arg(format!("-DNUMBERS={major},{minor},{patch},0"))
            .arg(format!("-DVERSION={major}.{minor}.{patch}"))
            .args(["-I", ".", "-I", FOLDER, "-O", "coff", "-i"])
            .arg(format!("{FOLDER}/browai.rc"))
            .arg("-o")
            .arg(&object)
            .status();
        made.is_ok_and(|made| made.success())
    });
    assert!(is_built, "windres, a part of MinGW, is needed for the icon");
    println!("cargo::rustc-link-arg-bins={}", object.display());
}

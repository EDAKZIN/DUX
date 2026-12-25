//! Incrusta el icono de DUX (`resources/dux.rc`) en el ejecutable.

use std::env;
use std::path::PathBuf;

use embed_resource::ParamsMacrosAndIncludeDirs;

fn main() {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("falta CARGO_MANIFEST_DIR"));
    let resources = manifest_dir.join("../../resources");
    let rc = resources.join("dux.rc");
    println!("cargo:rerun-if-changed={}", rc.display());
    println!(
        "cargo:rerun-if-changed={}",
        resources.join("dux.ico").display()
    );
    println!("cargo:rerun-if-changed=build.rs");
    // El .rc referencia "dux.ico" de forma relativa: resources/ va como directorio de include.
    embed_resource::compile(
        &rc,
        ParamsMacrosAndIncludeDirs(&[] as &[&str], &[resources.as_path()]),
    )
    .manifest_optional()
    .expect("no se pudo incrustar el icono de DUX");
}

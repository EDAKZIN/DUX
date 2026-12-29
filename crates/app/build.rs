//! Incrusta el icono y la información de versión de DUX (`resources/dux.rc`) en el ejecutable.

use std::env;
use std::path::PathBuf;

use embed_resource::ParamsMacrosAndIncludeDirs;

fn main() {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("falta CARGO_MANIFEST_DIR"));
    let resources = manifest_dir.join("../../resources");
    let rc = resources.join("dux.rc");
    let version = env::var("CARGO_PKG_VERSION").expect("falta CARGO_PKG_VERSION");
    let mut parts = version
        .split('.')
        .map(|part| part.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    let macros = [
        format!("DUX_VERSION=\"{version}\""),
        format!("DUX_VER_MAJOR={major}"),
        format!("DUX_VER_MINOR={minor}"),
        format!("DUX_VER_PATCH={patch}"),
    ];
    println!("cargo:rerun-if-changed={}", rc.display());
    println!(
        "cargo:rerun-if-changed={}",
        resources.join("dux.ico").display()
    );
    println!("cargo:rerun-if-changed=build.rs");
    // El .rc referencia "dux.ico" de forma relativa: resources/ va como directorio de include.
    embed_resource::compile(
        &rc,
        ParamsMacrosAndIncludeDirs(&macros, &[resources.as_path()]),
    )
    .manifest_optional()
    .expect("no se pudo incrustar el icono y la versión de DUX");
}

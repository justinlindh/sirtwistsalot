//! The header for C has to match the functions. `make screen-header` writes it anew.
use std::{env, fs, path::Path};

#[test]
fn the_header_is_up_to_date() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let config = cbindgen::Config::from_file(here.join("cbindgen.toml")).unwrap();
    let mut made = Vec::new();
    // Single files, since the rest of the workspace has nothing for C.
    cbindgen::Builder::new()
        .with_config(config)
        .with_src(here.join("src/ffi.rs"))
        .with_src(here.join("src/look.rs"))
        .with_src(here.join("src/update.rs"))
        .generate()
        .unwrap()
        .write(&mut made);
    let made = String::from_utf8(made).unwrap();

    let path = here.join("include/screen_core.h");
    if env::var_os("UPDATE_HEADER").is_some() {
        fs::write(&path, &made).unwrap();
    }
    let kept = fs::read_to_string(&path).unwrap_or_default();
    assert!(kept == made, "{} is out of date. Run `make screen-header`.", path.display());
}

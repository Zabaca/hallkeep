//! Puts what `bun run build` left in `console/dist` into the program, compressed as it is there.
//! Without it the program is built all the same, and its `/console` says how to add one.
//!
//! `HALLKEEP_CONSOLE=required` makes that an error, for a build that others are to use.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=HALLKEEP_CONSOLE");
    let here = |name| env::var_os(name).map(PathBuf::from).unwrap_or_default();
    let dist = here("CARGO_MANIFEST_DIR").join("../../console/dist");
    // Cargo watches a folder only when there is one, and builds every time when there is none. Where
    // it cannot be made, that is what happens.
    let _ = fs::create_dir_all(&dist);
    println!("cargo::rerun-if-changed={}", dist.display());

    let mut files = Vec::new();
    collect(&dist, "", &mut files)?;
    if !files.iter().any(|(name, _)| name == "index.html") {
        let how = "Run `bun install && bun run build` in `console`, then build again.";
        if env::var("HALLKEEP_CONSOLE").is_ok_and(|asked| asked == "required") {
            println!("cargo::error=The console is not built. {how}");
        } else {
            println!("cargo::warning=The console is not included in this build. {how}");
        }
        files.clear();
    }

    let mut list = String::from("&[");
    for (name, path) in &files {
        let packed = |ending: &str| {
            let name = format!("{name}{ending}");
            let packed = files.iter().find(|(other, _)| *other == name);
            packed.map_or_else(
                || "None".to_owned(),
                |(_, path)| format!("Some({})", bytes(path)),
            )
        };
        if name.ends_with(".gz") || name.ends_with(".br") {
            continue;
        }
        let (gzip, brotli) = (packed(".gz"), packed(".br"));
        write!(
            list,
            "File {{ name: {name:?}, plain: {}, gzip: {gzip}, brotli: {brotli} }},",
            bytes(path)
        )
        .map_err(io::Error::other)?;
    }
    list.push(']');
    fs::write(here("OUT_DIR").join("files.rs"), list)
}

fn bytes(path: &Path) -> String {
    format!("include_bytes!({:?})", path.display().to_string())
}

fn collect(folder: &Path, within: &str, files: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Ok(());
    };
    for entry in entries {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let name = format!("{within}{name}");
        if path.is_dir() {
            collect(&path, &format!("{name}/"), files)?;
        } else {
            files.push((name, path));
        }
    }
    files.sort();
    Ok(())
}

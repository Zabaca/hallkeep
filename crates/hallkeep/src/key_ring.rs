//! `hallkeep key-ring`: making the key ring, on the server's own machine.

use std::io::{self, Write};
use std::path::Path;

use hallkeep_keys::KeyRing;
use tempfile::NamedTempFile;

/// Never writes over a file: whoever loses a key ring loses what it encrypted.
pub fn new(file: &Path, if_missing: bool) -> Result<String, String> {
    if KeyRing::is_in(file) {
        return Err("a key ring was given where the name of a new file belongs. Give a file name without `hk_ring_` in it.".to_owned());
    }
    let shown = file.display();
    if file.is_dir() {
        return Err(format!(
            "{shown} is a folder. Give the name of a new file in it, such as {}.",
            file.join("key-ring").display()
        ));
    }
    let kept = || Ok(format!("{shown} is there and was left as it is."));
    if if_missing && file.exists() {
        return kept();
    }
    let line = KeyRing::new_line().map_err(|error| error.to_string())?;
    match write_new(file, line.as_bytes()) {
        Ok(()) => {}
        // Another start was quicker.
        Err(error) if if_missing && error.kind() == io::ErrorKind::AlreadyExists => return kept(),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(format!(
                "{shown} already exists and was left as it is. If it is a key ring in use, keep it. Otherwise give another file name."
            ));
        }
        Err(error) => {
            return Err(format!(
                "{shown} could not be written: {error}. Nothing was left behind. Give a file in a folder you may write to, on a disk with room."
            ));
        }
    }
    Ok(format!(
        "\
Wrote a new key ring to {shown}, readable only by you.

1. Copy it to a safe place that is not the database or its backups. Without it, the
   secrets in the database cannot be opened.
2. Start Hallkeep with {variable}={shown}

To give a key ring already in use a newer key, use this file's line and keep every older one:
- One copy of Hallkeep runs: add the line at the end and restart it.
- Several copies run: add the line above the last one in every copy's key ring and restart
  them all. Then move it to the end everywhere and restart them again.",
        variable = KeyRing::FILE_VARIABLE
    ))
}

/// The file appears whole or not at all. A temporary file is readable only by its owner, and
/// removed when anything fails.
fn write_new(file: &Path, content: &[u8]) -> io::Result<()> {
    let folder = match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let mut whole = NamedTempFile::new_in(folder)?;
    whole.write_all(content)?;
    whole.as_file().sync_all()?;
    whole.persist_noclobber(file)?;
    Ok(())
}

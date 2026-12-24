//! `hallkeep key-ring`: making the key ring, on the server's own machine.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use hallkeep_keys::KeyRing;

/// Never writes over a file: whoever loses a key ring loses what it encrypted.
pub fn new(file: &Path) -> Result<String, String> {
    let line = KeyRing::new_line().map_err(|error| error.to_string())?;
    let shown = file.display();
    let write = || -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(file)?;
        file.write_all(line.as_bytes())?;
        file.sync_all()
    };
    write().map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => format!(
            "{shown} already exists and was left as it is. If it is a key ring in use, keep it. Otherwise give another file name."
        ),
        _ => format!("{shown} could not be written: {error}. Give a file in a folder you may write to."),
    })?;
    Ok(format!(
        "Wrote a new key ring to {shown}, readable only by you.\n\
         \n\
         1. Copy it to a safe place that is not the database or its backups. Without it, the\n   \
            secrets in the database cannot be opened.\n\
         2. Start Hallkeep with {variable}={shown}\n\
         \n\
         To give a key ring in use a newer key, add this file's line to it as the last line.\n\
         Keep the older lines.",
        variable = KeyRing::FILE_VARIABLE
    ))
}

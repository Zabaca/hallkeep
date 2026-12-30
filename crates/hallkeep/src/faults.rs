//! What a command at the machine itself logs of a fault in Hallkeep. The server is another program with a log of its
//! own, where nothing of it stands, so the command says it after its error, for whoever is to report it.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;
use tracing_subscriber::EnvFilter;

/// Nothing of the crates that are not ours: they can write out what they were sent.
const LOGGED: &str = "off,hallkeep=error";

#[derive(Clone, Default)]
pub struct Faults(Arc<Mutex<Vec<u8>>>);

impl Write for Faults {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        lines.extend_from_slice(line);
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Faults {
    /// Listens from now on, for a command that has no log.
    pub fn listen() -> Self {
        let faults = Self::default();
        let to = faults.clone();
        let listens = tracing_subscriber::fmt()
            .with_env_filter(EnvFilter::new(LOGGED))
            .with_ansi(false)
            .with_writer(move || to.clone());
        // Somebody else listens already, and has the lines.
        let _ = listens.try_init();
        faults
    }

    /// The error with what was logged of it, if anything was.
    pub fn after(&self, said: String) -> String {
        let lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let lines = String::from_utf8_lossy(&lines);
        let lines = lines.trim_end();
        if lines.is_empty() {
            return said;
        }
        match serde_json::from_str(&said) {
            Ok(Value::Object(mut error)) => {
                let lines = lines.lines().map(Value::from).collect();
                error.insert("log".to_owned(), Value::Array(lines));
                format!("{:#}", Value::Object(error))
            }
            _ => format!("{}\nThe log:\n{lines}", said.trim_end()),
        }
    }
}

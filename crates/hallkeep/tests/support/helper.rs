//! Somebody who helps others to get in: with a key, the command and a shell.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

use super::Server;

/// Someone who helps, with a key and a shell.
pub struct Helper {
    pub server: String,
    pub key: String,
}

impl Helper {
    /// With the first key, which is an owner's.
    pub fn owner(server: &Server) -> Self {
        let (good, said) = super::run(&server.database, &["key", "create", "--owner", "--json"]);
        assert!(good, "{said}");
        let made: Value = serde_json::from_str(&said).unwrap();
        Self::with(server, &made)
    }

    pub fn with(server: &Server, made: &Value) -> Self {
        Self {
            server: server.base.clone(),
            key: made["secret"].as_str().unwrap().to_owned(),
        }
    }

    /// Another one, who may do less.
    pub fn makes(&self, server: &Server, role: &str) -> Self {
        let made = self.good(&format!(
            "hallkeep key create a-{role} --role {role} --json"
        ));
        Self::with(server, &serde_json::from_str(&made).unwrap())
    }

    /// Types a line just as it was printed, in a shell as people have one.
    pub fn types(&self, line: &str) -> (bool, String) {
        let program = Path::new(env!("CARGO_BIN_EXE_hallkeep"));
        let done = Command::new("/bin/sh")
            .args(["-c", line])
            .env_clear()
            .env("PATH", program.parent().unwrap())
            .env("HOME", env!("CARGO_TARGET_TMPDIR"))
            .env("HALLKEEP_SERVER", &self.server)
            .env("HALLKEEP_KEY", &self.key)
            .output()
            .unwrap();
        let said = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        println!("$ {line}\n{said}");
        assert!(!said.contains('\u{2014}') && !said.contains("/api/v1") || line.contains("--json"));
        (done.status.success(), said)
    }

    pub fn good(&self, line: &str) -> String {
        let (good, said) = self.types(line);
        assert!(good, "{line}: {said}");
        said
    }

    /// The explanation as programs get it and as people do.
    pub fn explain(&self, asked: &str) -> Told {
        let said = self.good(&format!("hallkeep explain {asked}"));
        let json = self.good(&format!("hallkeep explain {asked} --json"));
        let json: Value = serde_json::from_str(&json).unwrap();
        assert!(said.contains(&format!("[{}]", json["code"].as_str().unwrap())));
        Told { said, json }
    }

    /// Types what the explanation says to, one after the other, and gives the last answer.
    pub fn mends(&self, told: &Told) -> Value {
        assert_eq!(told.json["fix"]["yours"], true, "{}", told.said);
        let mut last = Value::Null;
        for line in told.commands() {
            let line = line.replace("OFFER", last["id"].as_str().unwrap_or_default());
            last = serde_json::from_str(&self.good(&format!("{line} --json"))).unwrap();
        }
        last
    }
}

/// An explanation.
pub struct Told {
    pub said: String,
    pub json: Value,
}

impl Told {
    pub fn code(&self) -> &str {
        self.json["code"].as_str().unwrap()
    }

    /// The lines that are there to be typed.
    pub fn commands(&self) -> Vec<&str> {
        let (_, fix) = self.said.split_once("\nWhat to do").unwrap();
        let lines = fix.lines().map(str::trim);
        lines.filter(|line| line.starts_with("hallkeep ")).collect()
    }

    pub fn who_mends(&self) -> &str {
        self.json["fix"]["who"].as_str().unwrap()
    }

    /// The steps with what became of each, but for those that nothing is known of.
    pub fn steps(&self) -> Vec<(&str, &str)> {
        let steps = self.json["steps"].as_array().unwrap().iter();
        let text = |step: &'_ Value, name: &str| -> &'static str {
            Box::leak(step[name].as_str().unwrap().to_owned().into_boxed_str())
        };
        steps
            .map(|step| (text(step, "step"), text(step, "state")))
            .filter(|(_, state)| *state == "done" || *state == "stopped")
            .collect()
    }

    pub fn has(&self, parts: &[&str]) {
        for part in parts {
            assert!(
                self.said.contains(part),
                "{part:?} is not in: {}",
                self.said
            );
        }
    }
}

/// How much there is in each table.
pub async fn everything(server: &Server) -> String {
    let count = "SELECT string_agg(table_name || ' ' || (xpath('/row/n/text()', query_to_xml(
            format('SELECT count(*) AS n FROM hallkeep.%I', table_name), false, true, '')))[1]::text,
            ', ' ORDER BY table_name)
        FROM information_schema.tables
        WHERE table_schema = 'hallkeep' AND table_type = 'BASE TABLE'";
    server.database.value(count).await
}

#![allow(clippy::string_slice, reason = "a test may panic")]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::*;
use crate::data::is_own_word;

/// Values in the sentences of the API that stand for one that somebody chooses. They are marked, and are
/// here so that a new one is either one of these or one of Hallkeep's own.
const CHOSEN: &[&str] = &[
    "Google",
    "WIKI_SECRET",
    "ada@example.com",
    "apps.wiki.secret",
    "groups.staff]\\ntitle",
    "https://app.example.com/scim/v2",
    "https://grafana.example.com/login/generic_oauth",
    "https://login.example.com",
    "https://notes.example.com/saml",
    "login@example.com",
    "smtp.example.com",
    "staff",
    "wiki.example.com",
    // Of a customer that a fix shows how to ask for.
    "Bakery",
    "Lakeside",
    "shop-7",
];

fn sources(folder: &Path, files: &mut Vec<PathBuf>) {
    for one in fs::read_dir(folder).unwrap() {
        let path = one.unwrap().path();
        if path.is_dir() {
            sources(&path, files);
        } else if !["description.rs", "tests.rs"]
            .iter()
            .any(|own| path.ends_with(own))
        {
            files.push(path);
        }
    }
}

/// The texts in a piece of Rust, each with what stands before it on its line.
fn texts(code: &str) -> Vec<(String, String)> {
    let mut texts = Vec::new();
    let code = code.split("\n#[cfg(test)]").next().unwrap_or_default();
    let (mut before, mut rest) = (String::new(), code);
    while let Some(letter) = rest.chars().next() {
        let after = &rest[letter.len_utf8()..];
        if rest.starts_with("//") {
            rest = after.find('\n').map_or("", |end| &after[end..]);
        } else if letter == '\'' && (after.starts_with("\"'") || after.starts_with("\\\"'")) {
            rest = &after[after.find("\"'").unwrap() + 2..];
        } else if letter == '"' {
            let mut text = String::new();
            let mut letters = after.char_indices();
            let end = loop {
                match letters.next().expect("a text has an end") {
                    (at, '"') => break at,
                    (_, '\\') => text.extend(letters.next().map(|(_, letter)| letter)),
                    (_, letter) => text.push(letter),
                }
            };
            texts.push((before.trim().to_owned(), text));
            before.clear();
            rest = &after[end + 1..];
        } else {
            if letter == '\n' {
                before.clear();
            }
            before.push(letter);
            rest = after;
        }
    }
    texts
}

/// Each word of the API's own in its sentences is here, or among those that somebody chooses. A new one is
/// marked until somebody has said which it is, and this says that it is missing.
#[test]
fn every_word_that_the_api_puts_in_quotes_is_known() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&here.join("../api/src"), &mut files);
    // What to do about a request is said there, and the API passes it on.
    files.push(here.join("../saml-sign-in/src/problem.rs"));
    let mut unknown = BTreeSet::new();
    let mut seen = 0;
    for file in files {
        for (before, text) in texts(&fs::read_to_string(&file).unwrap()) {
            // The description of the API is no answer.
            let is_said = ["what:", "example", ".more(", "#["];
            if !text.contains(' ') || is_said.iter().any(|begins| before.starts_with(begins)) {
                continue;
            }
            // One with half a pair of quotes goes on in another text.
            if text.matches('"').count() % 2 == 1 {
                continue;
            }
            for quoted in text.split('"').skip(1).step_by(2) {
                for word in quoted.split_whitespace() {
                    let word = word.trim_matches(['.', ',', ':', '(', ')', '[', ']', '\\']);
                    seen += 1;
                    let is_filled_in = word.contains('{') || word.contains("/api/v1");
                    if !(word.is_empty()
                        || is_filled_in
                        || is_own_word(word)
                        || CHOSEN.contains(&word))
                    {
                        unknown.insert(word.to_owned());
                    }
                }
            }
        }
    }
    assert!(seen > 200, "{seen}");
    assert_eq!(unknown, BTreeSet::new());
}

/// The codes with which the tools and `hallkeep mcp` refuse something themselves.
#[test]
fn every_code_of_the_tools_and_the_command_is_known() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&here.join("src"), &mut files);
    sources(&here.join("../cli/src"), &mut files);
    let (mut unknown, mut seen) = (BTreeSet::new(), 0);
    for file in files {
        let code = fs::read_to_string(&file).unwrap();
        let code = code.split("\n#[cfg(test)]").next().unwrap_or_default();
        let exits = code.split("Exit::").skip(1);
        let exits = exits.filter_map(|after| Some(after.split_once(',')?.1));
        for after in exits.chain(code.split("refused(").skip(1)) {
            let code = after.trim_start().strip_prefix('"');
            if let Some((code, _)) = code.and_then(|code| code.split_once('"')) {
                seen += 1;
                let is_code = code
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'_');
                if is_code && !is_own(code) {
                    unknown.insert(code.to_owned());
                }
            }
        }
    }
    assert!(seen > 30, "{seen}");
    assert_eq!(unknown, BTreeSet::new());
}

/// The codes, kinds, states and roles that the API answers with.
#[test]
fn every_choice_that_the_api_answers_with_is_known() {
    fn choices(value: &Value, all: &mut Vec<String>) {
        match value {
            Value::Array(some) => some.iter().for_each(|one| choices(one, all)),
            Value::Object(fields) => {
                let own = fields.get("enum").and_then(Value::as_array);
                all.extend(
                    own.into_iter()
                        .flatten()
                        .filter_map(|one| one.as_str().map(str::to_owned)),
                );
                fields.values().for_each(|one| choices(one, all));
            }
            _ => {}
        }
    }
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let described = fs::read_to_string(here.join("../../docs/api/openapi.json")).unwrap();
    let mut all = Vec::new();
    choices(&serde_json::from_str(&described).unwrap(), &mut all);
    assert!(all.len() > 200, "{}", all.len());
    all.retain(|word| !is_own(word));
    assert_eq!(all, Vec::<String>::new());
    assert!(WORDS.is_sorted(), "a word is found only in order");
}

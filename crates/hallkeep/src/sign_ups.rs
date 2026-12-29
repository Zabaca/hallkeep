//! What whoever runs Hallkeep says of people who sign up by themselves, for all apps (ticket 41).

use std::path::PathBuf;

use clap::Args;
use hallkeep_core::SIGN_UP_LETTERS;
use hallkeep_sign_up::{Domains, Shared, Throwaway, WrongList};

use crate::config::{Faults, Setting};

const MOST_LETTERS: u32 = 100_000;

#[derive(Args, Default)]
pub struct SignUpSettings {
    /// How many letters go out in a day to people who sign up to one app and have not typed their digits yet, from 1
    /// to 100000. One network has an eighth of it, and all apps together three times as many. [default: 1000]
    #[arg(long, env = "HALLKEEP_SIGN_UP_LETTERS_A_DAY", value_name = "NUMBER")]
    sign_up_letters_a_day: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_SIGN_UP_LETTERS_A_DAY_FILE", value_name = "FILE")]
    sign_up_letters_a_day_file: Option<PathBuf>,
    /// Domains whose addresses are thrown away, with commas between them: nobody signs up with one. A * takes in the
    /// list that comes with Hallkeep, and !example.com is taken after all. [default: none]
    #[arg(
        long,
        env = "HALLKEEP_SIGN_UP_THROWAWAY_DOMAINS",
        value_name = "DOMAINS"
    )]
    sign_up_throwaway_domains: Option<String>,
    /// A file with one of them on each line.
    #[arg(
        long,
        env = "HALLKEEP_SIGN_UP_THROWAWAY_DOMAINS_FILE",
        value_name = "FILE"
    )]
    sign_up_throwaway_domains_file: Option<PathBuf>,
    /// Domains at which many have an address who have nothing to do with each other, with commas between them, such
    /// as an internet provider's. Their addresses are not counted together. The large mail services are known.
    #[arg(long, env = "HALLKEEP_SIGN_UP_SHARED_DOMAINS", value_name = "DOMAINS")]
    sign_up_shared_domains: Option<String>,
    /// A file with one of them on each line.
    #[arg(
        long,
        env = "HALLKEEP_SIGN_UP_SHARED_DOMAINS_FILE",
        value_name = "FILE"
    )]
    sign_up_shared_domains_file: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct SignUpRules {
    pub letters_a_day: u32,
    pub domains: Domains,
}

impl SignUpSettings {
    /// None when something is wrong.
    pub fn read(&self, faults: &mut Faults) -> Option<SignUpRules> {
        let letters_a_day = self.letters_a_day(faults);
        let throwaway = list(
            faults,
            &Setting {
                name: "The list of throwaway domains",
                variable: "HALLKEEP_SIGN_UP_THROWAWAY_DOMAINS",
                example: "",
                given: self.sign_up_throwaway_domains.as_deref(),
                file: self.sign_up_throwaway_domains_file.as_deref(),
            },
            Throwaway::with,
        );
        let shared = list(
            faults,
            &Setting {
                name: "The list of shared domains",
                variable: "HALLKEEP_SIGN_UP_SHARED_DOMAINS",
                example: "",
                given: self.sign_up_shared_domains.as_deref(),
                file: self.sign_up_shared_domains_file.as_deref(),
            },
            Shared::with,
        );
        Some(SignUpRules {
            letters_a_day: letters_a_day?,
            domains: Domains {
                throwaway: throwaway?,
                shared: shared?,
            },
        })
    }

    fn letters_a_day(&self, faults: &mut Faults) -> Option<u32> {
        let setting = Setting {
            name: "How many letters go to people who sign up to one app",
            variable: "HALLKEEP_SIGN_UP_LETTERS_A_DAY",
            example: "",
            given: self.sign_up_letters_a_day.as_deref(),
            file: self.sign_up_letters_a_day_file.as_deref(),
        };
        let text = match setting.read() {
            Ok(Some(text)) => text,
            Ok(None) => return Some(SIGN_UP_LETTERS),
            Err(fault) => {
                faults.add(fault);
                return None;
            }
        };
        let letters = text.parse().ok();
        let letters = letters.filter(|number| (1..=MOST_LETTERS).contains(number));
        if letters.is_none() {
            faults.add(format!("HALLKEEP_SIGN_UP_LETTERS_A_DAY cannot be used. Give a number from 1 to {MOST_LETTERS}, or leave it out for {SIGN_UP_LETTERS}. [sign_up_letters_a_day_wrong]"));
        }
        letters
    }
}

/// None when it is wrong.
fn list<T: Default>(
    faults: &mut Faults,
    setting: &Setting<'_>,
    with: impl Fn(&str) -> Result<T, WrongList>,
) -> Option<T> {
    let read = setting.read_whole().and_then(|text| {
        let Some(text) = text else {
            return Ok(T::default());
        };
        // A variable has one line, mostly.
        let read = match text.contains('\n') {
            true => with(&text),
            false => with(&text.replace(',', "\n")),
        };
        let variable = setting.variable;
        read.map_err(|wrong| format!("{variable} cannot be used. {wrong} [{}]", wrong.code()))
    });
    read.map_err(|fault| faults.add(fault)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(settings: &SignUpSettings) -> Result<SignUpRules, String> {
        let mut faults = Faults::default();
        let read = settings.read(&mut faults);
        read.ok_or_else(|| faults.to_string())
    }

    #[test]
    fn nobody_is_turned_away_for_their_domain_until_the_operator_says_so() {
        let usual = read(&SignUpSettings::default()).unwrap();
        assert_eq!(usual.letters_a_day, SIGN_UP_LETTERS);
        assert!(!usual.domains.throwaway.has("robin@mailinator.com"));
        let set = read(&SignUpSettings {
            sign_up_letters_a_day: Some("50".to_owned()),
            sign_up_throwaway_domains: Some("*, bad.example,!yopmail.com".to_owned()),
            sign_up_shared_domains: Some("provider.example".to_owned()),
            ..SignUpSettings::default()
        });
        let set = set.unwrap();
        assert_eq!(set.letters_a_day, 50);
        for (address, is_thrown_away) in [
            ("robin@mailinator.com", true),
            ("robin@bad.example", true),
            ("robin@yopmail.com", false),
            ("robin@example.com", false),
        ] {
            let has = set.domains.throwaway.has(address);
            assert_eq!(has, is_thrown_away, "{address}");
        }
        let shared = &set.domains.shared;
        assert_eq!(shared.counted("robin@provider.example"), None);
        assert_eq!(shared.counted("robin@a.example"), Some("a.example"));
    }

    /// The line as whoever wrote the file sees it, and never what stands there.
    #[test]
    fn what_is_wrong_in_a_list_is_told_by_its_line() {
        let file = std::env::temp_dir().join(format!("hallkeep-{}", uuid::Uuid::new_v4()));
        std::fs::write(&file, "\n\n# ours, and theirs\nbad.example\nnot a secret\n").unwrap();
        let wrong = read(&SignUpSettings {
            sign_up_letters_a_day: Some("0".to_owned()),
            sign_up_throwaway_domains_file: Some(file.clone()),
            sign_up_shared_domains: Some("a.example,com".to_owned()),
            ..SignUpSettings::default()
        });
        std::fs::remove_file(&file).unwrap();
        let wrong = wrong.unwrap_err();
        for says in [
            "3 settings are missing or wrong",
            "[sign_up_letters_a_day_wrong]",
            "HALLKEEP_SIGN_UP_THROWAWAY_DOMAINS cannot be used. Line 5 is no domain",
            "[domain_line_wrong]",
            "HALLKEEP_SIGN_UP_SHARED_DOMAINS cannot be used. Line 2 is an ending",
            "[domain_line_ending]",
        ] {
            assert!(wrong.contains(says), "{says}: {wrong}");
        }
        assert!(!wrong.contains("secret"), "{wrong}");
    }
}

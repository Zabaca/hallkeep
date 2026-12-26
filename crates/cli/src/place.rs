//! Which Hallkeep to talk to, and with which key. The two always come from the same place, so that a
//! key that was saved for one server is never sent to another.

use std::net::{Ipv4Addr, Ipv6Addr};

use clap::Args;
use reqwest::Url;

use crate::problem::Problem;
use crate::profiles::Profiles;

const HEADING: &str = "Which Hallkeep";
const SERVER: &str = "HALLKEEP_SERVER";
const KEY: &str = "HALLKEEP_KEY";
const PROFILE: &str = "HALLKEEP_PROFILE";

#[derive(Args, Default)]
pub struct Place {
    /// Where it is, such as https://login.example.com [env: HALLKEEP_SERVER]
    #[arg(long, global = true, value_name = "ADDRESS", help_heading = HEADING)]
    pub server: Option<String>,
    /// The key to call it with. Others on this machine can see a flag, so the variable is better
    /// [env: HALLKEEP_KEY]
    #[arg(long, global = true, value_name = "KEY", help_heading = HEADING)]
    pub key: Option<String>,
    /// A server and its key, as "hallkeep profile save" saved them [env: HALLKEEP_PROFILE]
    #[arg(long, global = true, value_name = "NAME", help_heading = HEADING)]
    pub profile: Option<String>,
    /// Send the key over http too, where anyone on the way can read it. A server on this machine
    /// itself does not need this
    #[arg(long, global = true, help_heading = HEADING)]
    pub allow_http: bool,
    /// Answer in JSON, for programs. An error is JSON too, on standard error
    #[arg(long, global = true, help_heading = "Output")]
    pub json: bool,
}

/// A server and the key for it.
#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    pub server: Url,
    pub key: String,
    pub allow_http: bool,
}

impl Place {
    /// The flag that names a server, if one does. What is done at the machine itself has no use for it.
    pub fn elsewhere(&self) -> Option<&'static str> {
        let given = [
            ("--server", self.server.is_some()),
            ("--key", self.key.is_some()),
            ("--profile", self.profile.is_some()),
        ];
        given
            .iter()
            .find(|(_, given)| *given)
            .map(|(flag, _)| *flag)
    }

    /// What the flags say comes first, then the variables, then what is saved.
    pub fn find(
        &self,
        variable: &dyn Fn(&str) -> Option<String>,
        profiles: &Profiles,
    ) -> Result<Found, Problem> {
        let set = |name: &str| variable(name).filter(|value| !value.trim().is_empty());
        if let Some(name) = &self.profile {
            if self.server.is_some() || self.key.is_some() {
                return Err(Problem::usage(
                    "profile_and_server_given",
                    "A profile is a server and its key, and one of those is given too.",
                    "Leave out --profile, or leave out --server and --key.",
                ));
            }
            return self.saved(name, profiles);
        }
        let flags = self.server.is_some() || self.key.is_some();
        let (server, key) = (set(SERVER), set(KEY));
        let named = set(PROFILE);
        if !flags && named.is_some() && (server.is_some() || key.is_some()) {
            return Err(Problem::usage(
                "profile_and_server_given",
                format!(
                    "{PROFILE} is set, and {SERVER} or {KEY} is set too, so it is not clear which of them is meant."
                ),
                "Unset one of the two, or say it with --profile.",
            ));
        }
        match (self.server.clone().or(server), self.key.clone().or(key)) {
            (Some(server), Some(key)) => Ok(Found {
                server: address(&server, self.allow_http)?,
                key: key.trim().to_owned(),
                allow_http: self.allow_http,
            }),
            (Some(_), None) => Err(Problem::usage(
                "key_not_given",
                "There is a server and no key for it.",
                format!(
                    "Set {KEY}. An admin of the organization makes a key with \"hallkeep key create\". The very first is made on the server's own machine, with \"hallkeep key create --owner\". A saved profile is not looked at when a server is given."
                ),
            )),
            (None, Some(_)) => Err(Problem::usage(
                "server_not_given",
                "There is a key, and nothing says which server it is for.",
                format!(
                    "Set {SERVER}, or give --server, such as https://login.example.com. A saved profile is not looked at when a key is given."
                ),
            )),
            (None, None) => self.saved(named.as_deref().unwrap_or("default"), profiles),
        }
    }

    fn saved(&self, name: &str, profiles: &Profiles) -> Result<Found, Problem> {
        let mut all = profiles.read()?;
        if let Some(one) = all.remove(name) {
            let allow_http = one.allow_http || self.allow_http;
            return Ok(Found {
                server: address(&one.server, allow_http)?,
                key: one.key,
                allow_http,
            });
        }
        if name == "default" && all.is_empty() {
            return Err(Problem::usage(
                "server_not_given",
                "Nothing says which Hallkeep to talk to.",
                format!(
                    "Set {SERVER} to its address, such as https://login.example.com, and {KEY} to a key for it. \"hallkeep profile save\" then keeps them for the next time."
                ),
            ));
        }
        let names: Vec<_> = all.keys().map(String::as_str).collect();
        let fix = if names.is_empty() {
            "Nothing is saved yet. \"hallkeep profile save\" saves one.".to_owned()
        } else {
            format!(
                "Say --profile with one that is there: {}.",
                names.join(", ")
            )
        };
        Err(Problem::usage(
            "profile_unknown",
            format!("No profile is saved as {name}."),
            fix,
        ))
    }
}

/// The address of a server, when a key may be sent there.
pub fn address(sent: &str, allow_http: bool) -> Result<Url, Problem> {
    let wrong = |detail: &str, fix: String| Err(Problem::usage("server_wrong", detail, fix));
    let such_as = "Give one such as https://login.example.com.".to_owned();
    let sent = sent.trim();
    let whole = Url::parse(sent)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"));
    let Some(url) = whole else {
        // Never repeated: it can be the key, given in the wrong place.
        return wrong("The server is not a whole address.", such_as);
    };
    if !url.username().is_empty() || url.password().is_some() {
        return wrong(
            "The server's address has a name or a password in it.",
            such_as,
        );
    }
    if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
        let origin = url.origin().ascii_serialization();
        return wrong(
            "The server's address has more in it than where the server is.",
            format!("Give only this much of it: {origin}"),
        );
    }
    if url.scheme() == "http" && !allow_http && !is_this_machine(&url) {
        return Err(Problem::usage(
            "server_not_https",
            "The server's address begins with http://, so anyone on the way could read the key and use it.",
            "Give the address that begins with https://. If the network is yours alone, add --allow-http.",
        ));
    }
    Ok(url)
}

fn is_this_machine(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || host.parse().is_ok_and(|ip: Ipv4Addr| ip.is_loopback())
        || host.parse().is_ok_and(|ip: Ipv6Addr| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Profile;

    fn found(
        place: &Place,
        variables: &[(&str, &str)],
        profiles: &Profiles,
    ) -> Result<(String, String), String> {
        let variable = |name: &str| {
            let mut all = variables.iter();
            all.find(|(one, _)| *one == name)
                .map(|(_, value)| (*value).to_owned())
        };
        let found = place.find(&variable, profiles);
        found
            .map(|found| (found.server.to_string(), found.key))
            .map_err(|problem| problem.code().to_owned())
    }

    fn some(value: &str) -> Option<String> {
        Some(value.to_owned())
    }

    /// A key for one server must not reach another, whichever way each of them is given.
    #[test]
    fn a_saved_key_goes_only_to_the_server_it_was_saved_for() {
        let folder = tempfile::tempdir().unwrap();
        let profiles = Profiles::at(folder.path().join("hallkeep/profiles.json"));
        let none = Place::default();
        assert_eq!(found(&none, &[], &profiles), Err("server_not_given".into()));
        for name in ["default", "other"] {
            let profile = Profile {
                server: format!("https://{name}.example.com"),
                key: format!("key-of-{name}"),
                allow_http: false,
            };
            profiles.save(name, profile).unwrap();
        }
        let of = |name: &str| {
            Ok((
                format!("https://{name}.example.com/"),
                format!("key-of-{name}"),
            ))
        };
        let server = Place {
            server: some("https://elsewhere.example.com"),
            ..Place::default()
        };
        let key = Place {
            key: some("mine"),
            ..Place::default()
        };
        let profile = Place {
            profile: some("other"),
            ..Place::default()
        };
        let both = Place {
            profile: some("other"),
            server: some("https://elsewhere.example.com"),
            ..Place::default()
        };
        let unknown = Place {
            profile: some("third"),
            ..Place::default()
        };
        let elsewhere = Ok(("https://elsewhere.example.com/".into(), "mine".into()));
        let env_server = (SERVER, "https://elsewhere.example.com");
        let env_key = (KEY, " mine\n");
        type Case<'a> = (
            &'a Place,
            &'a [(&'a str, &'a str)],
            Result<(String, String), String>,
        );
        let cases: [Case<'_>; 14] = [
            (&none, &[], of("default")),
            (&none, &[(SERVER, ""), (KEY, " ")], of("default")),
            (&none, &[(PROFILE, "other")], of("other")),
            (&none, &[env_server, env_key], elsewhere.clone()),
            (&none, &[env_server], Err("key_not_given".into())),
            (&none, &[env_key], Err("server_not_given".into())),
            (
                &none,
                &[env_key, (PROFILE, "other")],
                Err("profile_and_server_given".into()),
            ),
            (&server, &[], Err("key_not_given".into())),
            (&server, &[env_key, (PROFILE, "other")], elsewhere.clone()),
            (&key, &[], Err("server_not_given".into())),
            (&key, &[env_server], elsewhere),
            (&profile, &[env_server, env_key], of("other")),
            (&both, &[], Err("profile_and_server_given".into())),
            (&unknown, &[], Err("profile_unknown".into())),
        ];
        for (at, (place, variables, expected)) in cases.into_iter().enumerate() {
            assert_eq!(found(place, variables, &profiles), expected, "case {at}");
        }
    }

    #[test]
    fn a_key_is_sent_only_where_nobody_on_the_way_can_read_it() {
        for good in [
            "https://login.example.com",
            "https://login.example.com/",
            " https://login.example.com:8443 ",
            "http://localhost:8080",
            "http://127.0.0.1:8080",
            "http://[::1]:8080",
        ] {
            assert!(address(good, false).is_ok(), "{good}");
        }
        for (bad, code) in [
            ("", "server_wrong"),
            ("login.example.com", "server_wrong"),
            ("login.example.com:8443", "server_wrong"),
            ("ftp://login.example.com", "server_wrong"),
            ("https://", "server_wrong"),
            ("https://robin:secret@login.example.com", "server_wrong"),
            ("https://login.example.com/api/v1", "server_wrong"),
            ("https://login.example.com/?a=b", "server_wrong"),
            ("http://login.example.com", "server_not_https"),
            ("http://localhost.example.com", "server_not_https"),
            ("http://10.0.0.7:8080", "server_not_https"),
        ] {
            assert_eq!(address(bad, false).unwrap_err().code(), code, "{bad}");
        }
        assert!(address("http://10.0.0.7:8080", true).is_ok());
        let secret = address("hk_key_hunter2", false).unwrap_err();
        assert!(!format!("{secret}{}", secret.to_json()).contains("hunter2"));
    }
}

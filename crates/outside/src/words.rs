//! What an admin has to know of an outside login before anything of it is saved. The API, the page of a try and
//! later the console say it alike.

use hallkeep_core::{LetsIn, OnlyIf, OutsideKind, as_seen};

/// Nothing in Hallkeep can stop this, so it is said and not hidden.
pub const WHOEVER_RUNS_IT: &str =
    "Whoever runs that server can come in as anybody here who uses it, as an owner too.";

/// What is given away to the other server by having its login.
pub fn they_learn(kind: &OutsideKind) -> String {
    let they = match kind {
        OutsideKind::Google => "Google learns",
        OutsideKind::GitHub => "GitHub learns",
        OutsideKind::OpenId { .. } | OutsideKind::Saml(_) => "Whoever runs that server learns",
    };
    format!(
        "{they} when your people sign in with it, and that they do so at your organization. It learns nothing of what they open."
    )
}

/// Whose accounts can come as far as our door. Who is let in is another matter.
pub fn who_could_come(kind: &OutsideKind, only: Option<&OnlyIf>) -> String {
    match (kind, only) {
        (OutsideKind::Google, None) => "Everybody with a Google account. They can then reach the page that says you do not know them.".to_owned(),
        (OutsideKind::Google, Some(only)) => {
            format!("Whoever has an account that Google manages for {}.", only.is)
        }
        (OutsideKind::GitHub, _) => "Everybody with a GitHub account. They can then reach the page that says you do not know them.".to_owned(),
        (OutsideKind::OpenId { .. }, None) | (OutsideKind::Saml(_), _) => "Everybody with an account at that server.".to_owned(),
        (OutsideKind::OpenId { .. }, Some(only)) => format!(
            "Whoever has an account at that server of which it says {} = {}.",
            only.claim,
            // One from before such marks were refused could turn the sentence around.
            as_seen(&only.is)
        ),
    }
}

/// Whom a login brings in who is new here, and with what. The setting is named as the log keeps it, and what it is
/// narrowed by comes in its quotes.
pub fn who_joins(lets_in: &str, only: Option<&str>) -> String {
    if lets_in != LetsIn::Everybody.as_str() {
        return "While it is on, somebody new joins by it only with an invitation, and gets what that says.".to_owned();
    }
    let of_which = only.map_or_else(String::new, |only| {
        format!(" of which that server says {only}")
    });
    format!(
        "While it is on, anybody with an account there{of_which} joins by it without an invitation, as a plain member: with no role, no group and no app."
    )
}

/// Where the other server learns of us, and where to find what we need of it.
pub fn found_at(kind: &OutsideKind) -> &'static str {
    match kind {
        OutsideKind::Google => {
            "In the Google Cloud console, under the credentials of a project: make an OAuth client ID of the type \"Web application\", and enter the return address under \"Authorized redirect URIs\"."
        }
        OutsideKind::GitHub => {
            "At GitHub, in the developer settings of your organization: make an OAuth app, and enter the return address as its \"Authorization callback URL\"."
        }
        OutsideKind::OpenId { .. } => {
            "In the settings of the other server, where apps are added: make one for the web, with a secret and the authorization code flow, and enter the return address as its redirect URI."
        }
        OutsideKind::Saml(_) => {
            "In the settings of the other server, where an app is added by hand: give it our metadata, or our ID and the return address. Have it tell people apart by an ID that never changes and not by their email address, since an address can go to somebody else one day."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal R60, its honest half: nobody is told that a login is narrower than it is.
    #[test]
    fn a_login_that_is_open_to_the_world_says_so() {
        let only = OnlyIf {
            claim: "hd".to_owned(),
            is: "northwind.example".to_owned(),
        };
        for kind in [OutsideKind::Google, OutsideKind::GitHub] {
            assert!(who_could_come(&kind, None).starts_with("Everybody with a"));
        }
        let narrowed = who_could_come(&OutsideKind::Google, Some(&only));
        assert!(narrowed.contains("northwind.example") && !narrowed.contains("Everybody"));
        let turned = OnlyIf {
            claim: "department".to_owned(),
            is: "sales\u{202e}".to_owned(),
        };
        let of_people = OutsideKind::OpenId {
            issuer: "https://login.northwind.example".to_owned(),
        };
        let told = who_could_come(&of_people, Some(&turned));
        assert!(told.ends_with("department = sales."), "{told:?}");
        let narrowed = who_joins("everybody", Some("\"hd: northwind.example\""));
        assert!(
            narrowed.contains("there of which that server says \"hd: northwind.example\" joins")
        );
        assert!(who_joins("everybody", None).contains("anybody with an account there joins"));
        assert!(who_joins("here_or_invited", None).contains("only with an invitation"));
        // GitHub signs nothing that could be asked for, whatever stands in the settings.
        assert!(who_could_come(&OutsideKind::GitHub, Some(&only)).starts_with("Everybody"));
    }
}

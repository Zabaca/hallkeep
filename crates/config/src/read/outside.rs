//! The outside logins of a file (ticket 44, part 7). Whether another server can be used as the file says only
//! Hallkeep itself knows, which has the rules for it.

use std::collections::BTreeSet;

use hallkeep_core::{
    At, GOOGLE_COMPANY, LetsIn, LoginCalled, LoginKind, MOST_THEIR_CERTIFICATES, OnlyIf,
    OutsideLoginId, TITLE_LENGTH, WantedOutsideLogin, WantedTheirSaml,
};

use super::doubts::CALLED;
use super::{Code, Part, Reader, Spot, within};
use crate::shape::LONGEST_OF_A_SERVER;
use crate::values::{self, Read, Wrong};

/// How long the name of an attribute can be, as in the API.
const LONGEST_ATTRIBUTE: usize = 256;

/// What the other server gives out or calls something, letter for letter.
fn as_given(sent: &str) -> Read<String> {
    no_longer(sent, LONGEST_OF_A_SERVER)
}

fn attribute(sent: &str) -> Read<String> {
    no_longer(sent, LONGEST_ATTRIBUTE)
}

fn no_longer(sent: &str, most: usize) -> Read<String> {
    let detail = if sent.is_empty() {
        "This is empty.".to_owned()
    } else if sent.len() > most {
        format!("This is longer than {most} bytes.")
    } else {
        return Ok(sent.to_owned());
    };
    Err(Wrong {
        detail,
        fix: "Take it from the other server's own settings, as it stands there.".to_owned(),
    })
}

impl Reader<'_> {
    pub(super) fn outside_logins(&mut self, file: &mut Part<'_>) -> Vec<WantedOutsideLogin> {
        let mut all = Vec::new();
        let mut names = BTreeSet::new();
        for (name, part) in self.named(file, "outside_logins", "outside_logins.*") {
            let (at, spot) = (part.at.clone(), part.spot);
            let Some(login) = self.outside_login(name, part) else {
                continue;
            };
            // A title is kept without what nobody sees, so two headings can say the same one.
            if !names.insert(login.called.clone()) {
                let detail = "This outside login is in the file before.";
                self.fault(spot, &at, Code::NamedTwice, detail, "Leave it out here.");
            }
            all.push(login);
        }
        let named = all.iter().map(|one| {
            let before = one.renamed_from.as_ref().map(|before| At {
                spot: before.spot,
                is: before.is.text(),
            });
            (one.called.text(), before)
        });
        let named: Vec<_> = named.collect();
        self.names_before("outside_logins", &named, |one| (&one.0, &one.1));
        all.sort_by_key(|one| one.spot);
        all
    }

    fn outside_login(&mut self, name: &str, mut part: Part<'_>) -> Option<WantedOutsideLogin> {
        let spot = part.spot;
        let called = self.login_called(&part.at, spot, name);
        let renamed_from = self.login_before(&mut part, called.as_ref());
        self.no_secret(&mut part);
        let kind = self.kind_of_login(&mut part);
        if let Some(kind) = &kind {
            self.not_of_this_kind(&mut part, kind.is);
        }
        let issuer = self.given(&mut part, "issuer");
        let client_id = self.given(&mut part, "client_id");
        let only = match self.only_domain(&mut part) {
            None => self.only_with(&mut part),
            only => only,
        };
        let lets_in = self.at_word(&mut part, "lets_in", &LetsIn::ALL, LetsIn::as_str);
        let enabled = self.flag(&mut part, "enabled");
        let saml = self.table(&mut part, "saml", "outside_logins.*.saml");
        let text = called.as_ref().map(LoginCalled::text).unwrap_or_default();
        let saml = saml.map(|part| self.their_saml(&text, part));
        self.done(part);
        Some(WantedOutsideLogin {
            spot,
            called: called?,
            renamed_from,
            kind: kind?,
            issuer,
            client_id,
            only,
            lets_in,
            enabled,
            saml: saml.unwrap_or_default(),
        })
    }

    fn login_called(&mut self, at: &str, spot: Spot, text: &str) -> Option<LoginCalled> {
        if let Some(id) = values::uuid(text) {
            return Some(LoginCalled::Id(OutsideLoginId::from_uuid(id)));
        }
        match values::title_kept(text) {
            Ok(title) => {
                let title = self.doubted((spot, CALLED), at, spot, title);
                Some(LoginCalled::Title(title))
            }
            Err(_) => self.wrong(
                spot,
                at,
                "An outside login is named by its title, which is what people read on the button.",
                format!("Give one line of 1 to {TITLE_LENGTH} characters in quotes, as in [outside_logins.\"Google\"]. One that shares its title with another is named by its id, from \"hallkeep outside-login list\"."),
            ),
        }
    }

    fn login_before(
        &mut self,
        part: &mut Part<'_>,
        called: Option<&LoginCalled>,
    ) -> Option<At<LoginCalled>> {
        const NAME: &str = "renamed_from";
        let before = self.may(part, NAME, |reader, at, spot, value| {
            let text = reader.text(at, spot, value)?;
            let is = reader.login_called(at, spot, text)?;
            Some(At { spot, is })
        })?;
        let (detail, fix) = match called {
            Some(called) if *called == before.is => (
                "This is what it is called here too.",
                "Leave this out, or give the title that it had before.",
            ),
            Some(LoginCalled::Id(_)) => (
                "An id stays as it is, so nothing was called otherwise before.",
                "Put the new title into the heading, and here the old one or the id.",
            ),
            _ => return Some(before),
        };
        self.wrong(before.spot, &within(&part.at, NAME), detail, fix)
    }

    /// **Neither the secret nor where it is kept.** An app's is kept as a hash, and a plan needs no more of it. This
    /// one Hallkeep has to show to the other server, so whatever makes a plan would have to hand it over, and the plan
    /// to keep it.
    fn no_secret(&mut self, part: &mut Part<'_>) {
        for name in ["client_secret", "secret"] {
            if let Some((spot, _)) = part.left.remove(name) {
                self.fault(
                    spot,
                    &within(&part.at, name),
                    Code::SecretInFile,
                    "No file says the secret of an outside login, nor where it is kept.",
                    "Take it out, and give the secret by itself: \"hallkeep outside-login set ID --secret-file FILE\", with - for FILE to type it. If the secret stood here and anyone else has seen the file, have the other server make a new one.",
                );
            }
        }
    }

    fn kind_of_login(&mut self, part: &mut Part<'_>) -> Option<At<LoginKind>> {
        const NAME: &str = "kind";
        if !part.left.contains_key(NAME) {
            self.lacks(
                part,
                NAME,
                "\"google\", \"github\", \"saml\", or \"open_id\" for any other that speaks OpenID Connect",
            );
        }
        self.at_word(part, NAME, LoginKind::ALL, LoginKind::as_str)
    }

    fn at_word<T: Copy>(
        &mut self,
        part: &mut Part<'_>,
        name: &str,
        all: &[T],
        as_str: fn(T) -> &'static str,
    ) -> Option<At<T>> {
        let value = part.left.get(name).map(|(_, value)| *value)?;
        let spot = self.spot_of(value);
        let is = self.word(part, name, all, as_str)?;
        Some(At { spot, is })
    }

    /// Says of each setting that only another kind of login has it, and reads it no further.
    fn not_of_this_kind(&mut self, part: &mut Part<'_>, kind: LoginKind) {
        use LoginKind::{GitHub, Google, OpenId, Saml};
        let of: [(&str, &[LoginKind], _, _); 5] = [
            (
                "issuer",
                &[OpenId, Saml],
                "Google and GitHub are known by their names.",
                "Leave it out, or give open_id as the kind for another server.",
            ),
            (
                "client_id",
                &[Google, GitHub, OpenId],
                "A server that speaks SAML gives out no client ID.",
                "Leave it out.",
            ),
            (
                "only_domain",
                &[Google],
                "Only Google says of which company an account is.",
                "Leave it out. For open_id there is \"only_with\", and no other can be narrowed.",
            ),
            (
                "only_with",
                &[OpenId],
                "This server signs nothing that could be asked for.",
                "Leave it out. For google there is \"only_domain\", and no other can be narrowed.",
            ),
            (
                "saml",
                &[Saml],
                "Only a server that speaks SAML has this.",
                "Leave it out, or give saml as the kind.",
            ),
        ];
        for (name, kinds, detail, fix) in of {
            if !kinds.contains(&kind)
                && let Some((spot, _)) = part.left.remove(name)
            {
                self.wrong::<()>(spot, &within(&part.at, name), detail, fix);
            }
        }
    }

    fn given(&mut self, part: &mut Part<'_>, name: &str) -> Option<At<String>> {
        self.may(part, name, |reader, at, spot, value| {
            let is = reader.held(at, spot, value, as_given)?;
            Some(At { spot, is })
        })
    }

    /// The domain of a company at Google, whose claim has one name.
    fn only_domain(&mut self, part: &mut Part<'_>) -> Option<At<Option<OnlyIf>>> {
        let domain = self.or_none(part, "only_domain", values::company_domain)?;
        let claim = GOOGLE_COMPANY.to_owned();
        let is = Some(domain.is).filter(|domain| !domain.is_empty());
        Some(At {
            spot: domain.spot,
            is: is.map(|is| OnlyIf { claim, is }),
        })
    }

    fn only_with(&mut self, part: &mut Part<'_>) -> Option<At<Option<OnlyIf>>> {
        const SUCH_AS: &str = "{ claim = \"department\", is = \"sales\" }";
        self.may(part, "only_with", |reader, at, spot, value| {
            let settings = ["claim", "is"];
            let mut part = reader.item(at, spot, value, settings, SUCH_AS)?;
            for name in settings {
                if !part.left.contains_key(name) {
                    reader.lacks(&part, name, SUCH_AS);
                }
            }
            let [claim, is] = settings.map(|name| reader.or_none(&mut part, name, as_given));
            let (claim, is) = (claim?.is, is?.is);
            match (claim.is_empty(), is.is_empty()) {
                (true, true) => Some(At { spot, is: None }),
                (false, false) => Some(At {
                    spot,
                    is: Some(OnlyIf { claim, is }),
                }),
                _ => reader.wrong(
                    spot,
                    at,
                    "Only one of the two is empty.",
                    format!("Give both, such as {SUCH_AS}, or leave both empty for none."),
                ),
            }
        })
    }

    /// Of the server of the login that the file calls `of`.
    fn their_saml(&mut self, of: &str, mut part: Part<'_>) -> WantedTheirSaml {
        let sign_in = self.may(&mut part, "sign_in_address", |reader, at, spot, value| {
            let is = reader.held(at, spot, value, values::link_address)?;
            Some(At { spot, is })
        });
        let certificates = self.certificates(&mut part, of, "the other server");
        let certificates = certificates.map(|(spot, all)| {
            if all.len() > MOST_THEIR_CERTIFICATES {
                self.wrong::<()>(
                    spot,
                    &within(&part.at, "certificates"),
                    format!(
                        "There are {} of these, and at most {MOST_THEIR_CERTIFICATES} are taken.",
                        all.len()
                    ),
                    "Leave out those that the server no longer uses.",
                );
            }
            self.their_certificates.extend(all);
            let is = Vec::new();
            At { spot, is }
        });
        let address_in = self.or_none(&mut part, "address_attribute", attribute);
        let name_in = self.or_none(&mut part, "name_attribute", attribute);
        self.done(part);
        WantedTheirSaml {
            sign_in,
            certificates,
            address_in,
            name_in,
        }
    }
}

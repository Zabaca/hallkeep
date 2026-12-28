//! What is said of a sign-in to an app with SAML, and of nothing else (ticket 32f).
//!
//! Whatever is quoted of a request was written by anybody at all. It stands in a sentence, and in a request
//! only as the address of the app's own server that it is.

use hallkeep_config::values::MOST_ANSWER_ADDRESSES;
use hallkeep_core::{
    Attempted, Cause, Compared, Differs, Event, LEFT_OUT, Permission, RequestFault, SamlConnection,
    SamlFault, SamlIdHolder, SamlNameFrom, SamlStop,
};
use serde_json::json;

use super::{FillIn, Fix, RequestShown, Teller, WhoFixes, at, either, elsewhere, listed, sent};
use crate::plans::words::named;

/// Which refusal it was, when it was one of a request by SAML and this organization may know.
pub fn fault(attempt: Option<&Attempted>) -> Option<SamlFault> {
    match &attempt?.event {
        Event::AppRequestRefused { saml, .. } => *saml,
        _ => None,
    }
}

/// How it begins that an address was sent. An app can also name one of its addresses by a number.
fn is_address(sent: &str) -> bool {
    sent.contains("://")
}

impl Teller<'_> {
    fn own_saml(&self) -> Option<&SamlConnection> {
        self.own_app().and_then(|app| app.saml())
    }

    fn saml_addresses(&self) -> Option<Vec<String>> {
        let addresses = self.own_saml()?.addresses.iter();
        Some(addresses.map(|one| one.address.clone()).collect())
    }

    /// The address that was asked for beside the nearest that the app has.
    pub(super) fn saml_compared(&self, sent: &str, allowed: &[String]) -> Option<Compared> {
        if !is_address(sent) {
            return None;
        }
        let now = self.saml_addresses();
        let now = now.filter(|now| !now.iter().any(|one| one == sent));
        hallkeep_core::compare(sent, now.as_deref().unwrap_or(allowed), false)
    }

    /// Whether what was wrong with the request is no more, as far as that shows here.
    pub(super) fn is_saml_mended(&self, fault: SamlFault, sent: Option<&str>) -> bool {
        self.own_saml().is_some_and(|saml| match fault {
            SamlFault::Address => sent.is_some_and(|sent| saml.has_address(sent)),
            SamlFault::NotSigned | SamlFault::SignedInside => !saml.checks_requests,
            SamlFault::WayNotMet
            | SamlFault::WayNotThere
            | SamlFault::NameKind
            | SamlFault::NameMeantFor => saml.answers_anyway,
            // What the app sends next is not known.
            SamlFault::NoApp
            | SamlFault::SeveralApps
            | SamlFault::WrongSignature
            | SamlFault::UnfitSignature
            | SamlFault::TooLong
            | SamlFault::Unreadable
            | SamlFault::NoIssuer
            | SamlFault::UnfitId
            | SamlFault::TooOld
            | SamlFault::NotYet
            | SamlFault::ForAnotherAddress
            | SamlFault::AnotherVersion
            | SamlFault::AnotherBinding
            | SamlFault::AsksForSomeone => false,
        })
    }

    /// Of a fault that `RequestFault` alone does not say.
    pub(super) fn why_saml(&self, why: RequestFault, sent: Option<&str>) -> Option<String> {
        let (app, the_app) = (self.app(), self.the_app());
        let sent = sent?;
        match why {
            RequestFault::RedirectAddress if !is_address(sent) => Some(format!(
                "{the_app} asked to be answered at {sent}, and it has none here."
            )),
            RequestFault::RedirectAddress => Some(format!(
                "{the_app} asked to be answered at an address that it does not have here."
            )),
            RequestFault::AppNotProven => Some(format!(
                "{the_app} sent {sent}. So Hallkeep could not know that it was {app}, and answered nothing."
            )),
            RequestFault::Unreadable | RequestFault::NotSupported | RequestFault::WayOfSignIn => {
                Some(format!("{the_app} sent {sent}."))
            }
            _ => None,
        }
    }

    /// What mends a request by SAML.
    pub(super) fn fix_saml(&self, fault: SamlFault, attempt: Option<&Attempted>) -> Fix {
        let (app, the_app) = (self.app(), self.the_app());
        let keeper = |detail: String| elsewhere(WhoFixes::AppKeeper, detail);
        // What is wrong between what it asks for and what it is set up to get is said where that was found.
        if let Some(Event::AppRequestRefused {
            told_app: Some(told),
            ..
        }) = attempt.map(|attempt| &attempt.event)
        {
            return keeper(told.detail.clone());
        }
        let library = format!("This is set in {app} itself, or in the library it signs in with.");
        match fault {
            SamlFault::NoApp => keeper(format!(
                "What an app with SAML calls itself has to be its \"saml.id\" here, letter for letter. \"GET {}/apps\" shows it for each.",
                self.at()
            )),
            SamlFault::Address => self.fix_saml_address(attempt),
            SamlFault::SeveralApps => keeper(format!(
                "Several apps here have the same id, as with a service at which you have two accounts. Have the app name the address that it wants the answer at (AssertionConsumerServiceURL), which says which of them it is. {library}"
            )),
            SamlFault::NotSigned => self.fix_unchecked(format!(
                "Have {app} sign its requests, with the certificate that Hallkeep has of it."
            )),
            SamlFault::SignedInside => self.fix_unchecked(format!(
                "Have {app} send its requests by redirect (HTTP-Redirect): only there a signature is checked."
            )),
            SamlFault::WrongSignature => elsewhere(
                WhoFixes::Admin,
                format!(
                    "Look before you change anything: somebody else may be sending requests in the name of {app}. Compare the fingerprint of the certificate in the settings of {app} with those that \"GET {}/apps/{}\" shows. Only if {app} has a new one, give that one to Hallkeep: \"hallkeep saml read\" takes it out of its metadata.",
                    self.at(),
                    self.app_name()
                ),
            ),
            SamlFault::UnfitSignature => keeper(format!(
                "Have {app} sign its requests with RSA and SHA-256, which is the one way that is taken. {library}"
            )),
            SamlFault::TooLong => keeper(format!(
                "Have {app} leave out of its request, or of the RelayState beside it, what it does not need. {library}"
            )),
            SamlFault::Unreadable => keeper(format!(
                "Open {app} again, from its beginning: an address that was copied is often cut. If it goes on, what {app} sends is not what SAML says. {library}"
            )),
            SamlFault::NoIssuer => keeper(format!(
                "Have the app say in its request what it is called (Issuer): that is its \"saml.id\" here, letter for letter. {library}"
            )),
            SamlFault::UnfitId => keeper(format!(
                "Each request needs an id of its own (ID) that begins with a letter or _ and has no spaces. {library}"
            )),
            SamlFault::TooOld | SamlFault::NotYet => {
                let here = attempt.map_or_else(String::new, |attempt| {
                    format!(" It was {} here when the request came.", at(attempt.at))
                });
                keeper(format!(
                    "Open {app} again, from its beginning, and not by a page that was left open. If it goes on, the clock of {app} or that of Hallkeep is wrong.{here}"
                ))
            }
            SamlFault::ForAnotherAddress => keeper(format!(
                "Set the address in {app} that it sends people to for signing in to {}/saml/{}/sign-in, letter for letter.",
                self.issuer,
                self.by.organization().as_uuid()
            )),
            SamlFault::AnotherVersion => keeper(format!(
                "Have {app} use SAML 2.0. An app that has only an older one cannot be connected."
            )),
            SamlFault::AnotherBinding => keeper(format!(
                "Have {app} ask to be answered by POST (HTTP-POST as ProtocolBinding), or not say it at all. {library}"
            )),
            SamlFault::AsksForSomeone => keeper(format!(
                "Have {app} leave out whom it wants to come (Subject): Hallkeep says who somebody is, and is not told. {library}"
            )),
            // These have their words from where they were found.
            SamlFault::NameKind
            | SamlFault::NameMeantFor
            | SamlFault::WayNotMet
            | SamlFault::WayNotThere => keeper(format!(
                "{the_app} asks for something else than it is set up to get. \"GET {}/apps/{}\" shows what that is.",
                self.at(),
                self.app_name()
            )),
        }
    }

    /// To check no more whether requests are signed comes last, with what that means.
    fn fix_unchecked(&self, first: String) -> Fix {
        let app = self.app();
        self.admin(
            Permission::ManageApps,
            format!(
                "{first} Only if {app} has no such setting, stop checking, as here. From then on anybody can begin a sign-in in the name of {app}, and what {app} asks for, such as a second step, can be left out on the way. The answer still goes to the addresses of {app} alone."
            ),
            self.change_app(json!({ "saml": { "checks_requests": false } })),
        )
    }

    fn fix_saml_address(&self, attempt: Option<&Attempted>) -> Fix {
        let app = self.app();
        let addresses = self.saml_addresses().unwrap_or_default();
        let Some(compared) = self.compared(attempt) else {
            let has = match addresses.as_slice() {
                [] => String::new(),
                has => format!(" It has {} here.", either(has.iter().map(|one| named(one)))),
            };
            let by_number = attempt.and_then(sent).is_some_and(|sent| !is_address(sent));
            let what = if by_number {
                format!(
                    "Have {app} name the address itself (AssertionConsumerServiceURL), or give the address that it means the same number here as {app} has for it."
                )
            } else {
                format!(
                    "Set the address in {app} that it wants the answer at to one that it has here."
                )
            };
            return elsewhere(WhoFixes::AppKeeper, format!("{what}{has}"));
        };
        let first = format!(
            "Set the address in {app} that it wants the answer at to {}, letter for letter.",
            named(&compared.registered)
        );
        let warning = format!(
            "people are sent there with an answer that signs them in to {app}, and whoever wrote the request may not have been {app}."
        );
        let add = format!(
            "send it among \"saml.addresses\" with \"PATCH {at}/apps/{name}\", together with every one that is there now, which \"GET {at}/apps/{name}\" shows. What is sent takes the place of all of them.",
            at = self.at(),
            name = self.app_name()
        );
        let own = self.own_saml().filter(|saml| {
            compared.is_at_the_same_place() && saml.addresses.len() < MOST_ANSWER_ADDRESSES
        });
        if let Some(saml) = own {
            let has = saml.addresses.iter();
            let has = has.map(|one| json!({ "address": one.address, "number": one.number }));
            let sent = json!({ "address": compared.sent, "number": null });
            let all: Vec<_> = has.chain([sent]).collect();
            return self.admin(
                Permission::ManageApps,
                format!(
                    "{first} Only if {app} is meant to be answered at the one that was sent, let it have that one too, as here, and look at it twice: {warning}"
                ),
                self.change_app(json!({ "saml": { "addresses": all } })),
            );
        }
        let is_elsewhere = compared
            .differences
            .iter()
            .any(|one| matches!(one.what, Differs::Host | Differs::Port));
        let detail = if is_elsewhere {
            format!(
                "{first} If {app} is at the other place too, look at that address twice: {warning} Then {add}"
            )
        } else if compared.sent.contains(LEFT_OUT) {
            format!(
                "{first} If the one that was sent is right, take it from the settings of {app}, where it is whole, and {add}"
            )
        } else {
            first
        };
        elsewhere(WhoFixes::AppKeeper, detail)
    }

    /// Whose name it is that somebody would have at the app, as far as that is known here.
    fn whose_name<'b>(&'b self, attempt: Option<&'b Attempted>) -> (&'b [SamlIdHolder], bool) {
        // What is so now comes before what was so then.
        if let Some(SamlStop::NameOfSomeoneElse { was, elsewhere }) = &self.found.stops {
            return (was, *elsewhere);
        }
        match attempt.map(|attempt| &attempt.event) {
            Some(Event::SamlNameRefused { was, elsewhere, .. }) => (was, *elsewhere),
            _ => (&[], false),
        }
    }

    /// Whether the decision's yes is not all there is to it, and the rest is not known here: what another
    /// organization's app would call them, and whether it is still told too much.
    pub(super) fn is_open_unsure(&self, cause: &Cause) -> bool {
        match cause {
            Cause::ToldTooMuch => true,
            Cause::NameOfSomeoneElse => self.is_anothers(),
            _ => false,
        }
    }

    /// Why somebody whom the decision lets in does not get in.
    pub(super) fn why_kept_out(&self, cause: &Cause, attempt: Option<&Attempted>) -> String {
        let (app, the_app, them) = (self.app(), self.the_app(), self.them());
        match cause {
            Cause::AddressNeeded => format!(
                "{the_app} knows people by their address. Whoever has not shown that one is theirs, or does not want it told, does not get in."
            ),
            Cause::ToldTooMuch => format!(
                "With all the groups and roles of {them}, what {app} is told of them is longer than an app takes."
            ),
            _ => {
                let (was, elsewhere) = self.whose_name(attempt);
                let mut whose: Vec<_> = was.iter().map(|one| named(&one.name)).collect();
                if elsewhere {
                    whose.push("somebody of another organization".to_owned());
                }
                let whose = if whose.is_empty() {
                    "somebody else".to_owned()
                } else {
                    listed(whose.into_iter())
                };
                format!(
                    "What {app} would call {them} is what it calls {whose}. So {them} would open what is not theirs, and is not let in until somebody says whose it is."
                )
            }
        }
    }

    pub(super) fn fix_kept_out(&self, cause: &Cause, attempt: Option<&Attempted>) -> Fix {
        let (app, them) = (self.app(), self.them());
        if self.is_anothers() {
            return elsewhere(
                WhoFixes::OtherOrganization,
                format!(
                    "Ask the organization that {app} belongs to. It decides what people are called there and what {app} is told of them."
                ),
            );
        }
        match cause {
            Cause::AddressNeeded => elsewhere(
                WhoFixes::Person,
                format!(
                    "Ask them to open {app} themselves. On the way they are asked for what is missing, or told what they can do."
                ),
            ),
            Cause::ToldTooMuch => elsewhere(
                WhoFixes::Admin,
                format!(
                    "Have {app} told of fewer: take the groups or the roles out of its \"saml.attributes\" with \"PATCH {}/apps/{}\", if it does not need them, or {them} out of groups that they do not need.",
                    self.at(),
                    self.app_name()
                ),
            ),
            _ => self.fix_name(attempt),
        }
    }

    /// The name is given with everybody who had it, or another one is.
    fn fix_name(&self, attempt: Option<&Attempted>) -> Fix {
        let (app, them) = (self.app(), self.them());
        let Some(person) = &self.found.person else {
            return elsewhere(
                WhoFixes::Admin,
                format!("Find out who it was, and ask with that person and {app}."),
            );
        };
        let (was, elsewhere) = self.whose_name(attempt);
        let by_address = self
            .own_saml()
            .is_some_and(|saml| saml.naming.from == SamlNameFrom::Address);
        let theirs = if by_address {
            "their address"
        } else {
            "the id that they have here"
        };
        let give = |detail: &'static str, was: &[SamlIdHolder]| {
            let mut body = json!({ "person": person.id.as_uuid(), "id_there": "{id}" });
            if let Some(body) = body.as_object_mut().filter(|_| !was.is_empty()) {
                let was: Vec<_> = was.iter().map(|one| one.id.as_uuid()).collect();
                body.insert("was".to_owned(), json!(was));
            }
            let path = format!("/apps/{}/saml/people", self.app_name());
            RequestShown {
                fill_in: vec![FillIn { name: "id", detail }],
                ..self.request("POST", &path, Some(body))
            }
        };
        let another = format!(
            "make an id for {them} in {app} that nobody had, and give them that one, as here"
        );
        if elsewhere || was.is_empty() {
            return self.admin(
                Permission::ManageApps,
                format!(
                    "Nobody here can say that the name is theirs now, since it was somebody's of another organization too, or it is not known whose. So {another}."
                ),
                vec![give(ANOTHER_ID, &[])],
            );
        }
        self.admin(
            Permission::ManageApps,
            format!(
                "If what is in {app} under this name is to be open to {them} now, as when it is the same person who came back, give them that name, as here: it is {theirs}, unless they were given another one. If not, {another}, and leave out whose it was."
            ),
            vec![give(THE_NAME, was)],
        )
    }
}

const THE_NAME: &str =
    "What the app calls them, letter for letter. It is in the app, in its list of people.";
const ANOTHER_ID: &str = "What the app calls them, letter for letter, once it was made there.";

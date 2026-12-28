//! What is said of a sign-in to an app with SAML, and of nothing else (ticket 32f).
//!
//! Whatever is quoted of a request was written by anybody at all. It stands in a sentence, and in a request
//! only as the address of the app's own server that it is.

use hallkeep_config::values::MOST_ANSWER_ADDRESSES;
use hallkeep_core::{
    Acting, Attempted, Cause, Compared, Differs, Event, LEFT_OUT, Permission, RequestFault,
    SAML_ADDRESS_NUMBER, SamlApp, SamlConnection, SamlFault, SamlIdHolder, SamlNameAsked,
    SamlNameFormat, SamlNameFrom, SamlSetup, SamlStop, SignInFound,
};
use serde_json::{Value, json};

use super::{
    AppState, FillIn, Fix, RequestShown, Teller, WhoFixes, at, either, elsewhere, listed, sent,
    when,
};
use crate::Storage;
use crate::plans::words::named;

/// Finds what only shows where an answer can be signed: that an app of the organization's own would be told
/// more of the person than it takes. A sign-in looks at that before anything else that the decision leaves
/// open. False when it cannot be told.
pub async fn is_measured(
    storage: &impl Storage,
    setup: &dyn SamlSetup,
    by: &Acting,
    found: &mut SignInFound,
) -> bool {
    let (Some(app), Some(Ok(roles))) = (&found.app, &found.opens) else {
        return true;
    };
    let AppState::Own(own) = &app.state else {
        return true;
    };
    let Some(connection) = own.saml() else {
        return true;
    };
    let app = SamlApp {
        app: app.name.clone(),
        owner: by.organization(),
        version: own.version,
        connection: connection.clone(),
    };
    let measured = match storage.saml_keys(by).await {
        Ok(Some(keys)) => setup.is_too_much(&keys, &app, &found.groups, roles),
        Ok(None) => Err("There is no key.".to_owned()),
        Err(error) => Err(error.to_string()),
    };
    match measured {
        Ok(is_too_much) => {
            if is_too_much {
                found.stops = Some(SamlStop::ToldTooMuch);
            }
            true
        }
        Err(error) => {
            tracing::warn!(
                code = "saml_answer_not_measured",
                error,
                "How long an answer for an app with SAML would be is not known, so an explanation goes without it."
            );
            false
        }
    }
}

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
            SamlFault::Address => {
                sent.is_some_and(|sent| match sent.strip_prefix(SAML_ADDRESS_NUMBER) {
                    Some(number) => {
                        let mut has = saml.addresses.iter().filter_map(|one| one.number);
                        has.any(|one| one.to_string() == number)
                    }
                    None => saml.has_address(sent),
                })
            }
            // Then nobody looks at a signature.
            SamlFault::NotSigned
            | SamlFault::SignedInside
            | SamlFault::WrongSignature
            | SamlFault::UnfitSignature => !saml.checks_requests,
            SamlFault::EmailNames | SamlFault::PersistentNames | SamlFault::OtherNames => {
                let asked = fault.asked_name();
                saml.answers_anyway || asked.is_some_and(|one| one.is_met_by(saml.naming.format))
            }
            // For whom the names are that it asked for is not written down.
            SamlFault::NameMeantFor | SamlFault::WayNotMet | SamlFault::WayNotThere => {
                saml.answers_anyway
            }
            // What the app sends next is not known.
            SamlFault::NoApp
            | SamlFault::SeveralApps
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
                "{the_app} asked to be answered at {sent}, and it had none here."
            )),
            RequestFault::RedirectAddress => Some(format!(
                "{the_app} asked to be answered at an address that it did not have here."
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
        let app = self.app();
        let keeper = |detail: String| elsewhere(WhoFixes::AppKeeper, detail);
        let library = format!("This is set in {app} itself, or in the library it signs in with.");
        match fault {
            SamlFault::NoApp => keeper(format!(
                "What an app with SAML calls itself has to be its \"saml.id\" here, letter for letter. \"GET {}/apps\" shows it for each.",
                self.at()
            )),
            SamlFault::Address => self.fix_saml_address(attempt),
            SamlFault::SeveralApps => keeper(format!(
                "Several apps here had the same id when this came, as with a service at which you have two accounts. Have the app name the address that it wants the answer at (AssertionConsumerServiceURL), which says which of them it is. {library}"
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
                    "Look before you change anything: somebody else may be sending requests in the name of {app}. Sign in to {app} as whoever looks after it, and take the certificate out of its own settings, never out of a message or a request. \"GET {}/apps/{}\" shows the fingerprints of those that Hallkeep has. Only if the one in {app} is another one, give it to Hallkeep with {}. What is given takes the place of all that are there, so name each that is to stay as well, by its fingerprint.",
                    self.at(),
                    self.app_name(),
                    self.set("certificates", &json!(["CERTIFICATE"]))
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
            SamlFault::EmailNames
            | SamlFault::PersistentNames
            | SamlFault::OtherNames
            | SamlFault::NameMeantFor
            | SamlFault::WayNotMet
            | SamlFault::WayNotThere => keeper(self.fix_what_it_asks_for(fault, attempt)),
        }
    }

    /// A setting of the app here beside the request that changes it. The command makes one of its own out of it.
    fn set(&self, field: &str, value: &Value) -> String {
        format!(
            "\"saml.{field}\": {value} in \"PATCH {}/apps/{}\"",
            self.at(),
            self.app_name()
        )
    }

    /// What is known of an app that people are sent to with an answer as it is set now. Then nothing here is
    /// to be made less strict for a request that anybody can have written (refusal R17).
    pub(super) fn is_answered(&self) -> Option<String> {
        let last = self.found.answered?;
        Some(format!(
            "People are sent to {} with an answer as it is set now{}",
            self.app(),
            when(last)
        ))
    }

    /// Whether the fix says that by itself.
    pub(super) fn is_said(fault: SamlFault) -> bool {
        matches!(
            fault,
            SamlFault::Address
                | SamlFault::NotSigned
                | SamlFault::SignedInside
                | SamlFault::EmailNames
                | SamlFault::PersistentNames
                | SamlFault::OtherNames
                | SamlFault::NameMeantFor
                | SamlFault::WayNotThere
        )
    }

    /// The same where it is all that there is to say first. People can have been sent there from Hallkeep's own
    /// page alone, and then the app's own requests may never have been right. `both` says how to bring them
    /// together, in words and with no command.
    fn not_for_this_alone(&self, both: &str) -> Option<String> {
        let (answered, app) = (self.is_answered()?, self.app());
        Some(format!(
            "Change nothing here because of this request alone. {answered}, and not with this request. A link on any page can ask for this in the name of {app}. If it happens each time somebody begins in {app} itself, the two are set up differently: {both}"
        ))
    }

    /// What it asked for and did not get is in the log, as it was then. What there is to do goes by how the
    /// app is set up now.
    fn fix_what_it_asks_for(&self, fault: SamlFault, attempt: Option<&Attempted>) -> String {
        let app = self.app();
        let was = match attempt.map(|attempt| &attempt.event) {
            Some(Event::AppRequestRefused {
                told_app: Some(told),
                ..
            }) => told.detail.as_str(),
            _ => "The app asked for something else than it was set up to get.",
        };
        let anyway = format!(
            "If {app} cannot be told to ask for something else, {} lets people in all the same.",
            self.set("answers_anyway", &json!(true))
        );
        let Some(saml) = self.own_saml() else {
            return was.to_owned();
        };
        let gets = saml.naming.format.in_the_standard();
        let its_own = match fault {
            SamlFault::NameMeantFor => match &saml.naming.meant_for {
                Some(_) => format!(
                    "have it ask for names that are for what \"GET {}/apps/{}\" shows (SPNameQualifier)",
                    self.at(),
                    self.app_name()
                ),
                None => "have it ask for names without a SPNameQualifier".to_owned(),
            },
            SamlFault::WayNotMet | SamlFault::WayNotThere => {
                "have it ask for no way to sign in (RequestedAuthnContext)".to_owned()
            }
            _ => format!("have it ask for {gets} (NameIDFormat)"),
        };
        let here = match fault {
            SamlFault::EmailNames => {
                "have Hallkeep call people there by their address, as emailAddress. Whoever is called something else is somebody else to the app"
            }
            SamlFault::PersistentNames => {
                "have Hallkeep call people there by their permanent id, as persistent. Whoever is called something else is somebody else to the app"
            }
            SamlFault::NameMeantFor => "have Hallkeep say the one that the app has",
            _ => "have Hallkeep answer all the same with what there is",
        };
        let both = format!("In {app}, {its_own}, or {here}.");
        if let Some(alone) = self.not_for_this_alone(&both) {
            return match fault {
                // Whoever signs in in another way gets in.
                SamlFault::WayNotMet => was.to_owned(),
                _ => format!("{was} {alone}"),
            };
        }
        const SOMEBODY_ELSE: &str = "Whoever is called something else is somebody else to the app.";
        let naming = |field: &str, value: &str| self.set(&format!("naming.{field}"), &json!(value));
        // Where they come from decides the kind, unless somebody set both.
        let kind = |from: SamlNameFrom, format: SamlNameFormat| {
            if saml.naming.from == from {
                naming("format", format.as_str())
            } else {
                naming("from", from.as_str())
            }
        };
        let set = match fault.asked_name() {
            Some(SamlNameAsked::Email) => Some(kind(SamlNameFrom::Address, SamlNameFormat::Email)),
            Some(SamlNameAsked::Persistent) => {
                Some(kind(SamlNameFrom::PermanentId, SamlNameFormat::Persistent))
            }
            _ => None,
        };
        match (fault, set) {
            (_, Some(set)) => format!(
                "{was} In {app}, {its_own}, or give it what it asks for with {set}. {SOMEBODY_ELSE} {anyway}"
            ),
            (SamlFault::OtherNames, None) => format!(
                "{was} No such name is made here. In {app}, have it ask for emailAddress or persistent (NameIDFormat). {anyway}"
            ),
            (SamlFault::NameMeantFor, None) => format!(
                "{was} Give Hallkeep what {app} has there, with {}. What was asked for is not written down, so if that was changed since, open {app} again. {anyway}",
                naming("meant_for", "QUALIFIER")
            ),
            _ => format!("{was} {anyway}"),
        }
    }

    /// To check no more whether requests are signed comes last, with what that means.
    fn fix_unchecked(&self, first: String) -> Fix {
        let app = self.app();
        let both = format!(
            "Hallkeep is set to take only what {app} signed. {first} Only if {app} has no such setting, have Hallkeep check no more, and then anybody can begin a sign-in in its name."
        );
        if let Some(alone) = self.not_for_this_alone(&both) {
            return elsewhere(WhoFixes::AppKeeper, alone);
        }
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
            let both = format!("{what}{has}");
            let detail = self.not_for_this_alone(&both).unwrap_or(both);
            return elsewhere(WhoFixes::AppKeeper, detail);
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
        if let Some(answered) = self.is_answered() {
            return elsewhere(
                WhoFixes::AppKeeper,
                format!(
                    "{answered}, and the address that was sent is not one of those that it has here. A link on any page can ask for this in the name of {app}. If it happens each time somebody begins in {app} itself, the two are set up differently: its own settings show where it wants the answer (assertion consumer service, or ACS URL), and that has to be {}, letter for letter. If it is to be answered at the one that was sent as well, look at that one twice: {warning} Then {add}",
                    named(&compared.registered)
                ),
            );
        }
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
    /// organization's app would call them, and whether it would be told too much.
    pub(super) fn is_open_unsure(&self, cause: &Cause) -> bool {
        match cause {
            Cause::ToldTooMuch => self.is_anothers() || !self.is_measured,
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
                "With all the groups and roles of {them}, what {app} is told of them {} longer than an app takes.",
                if attempt.is_some() { "was" } else { "is" }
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

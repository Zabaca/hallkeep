//! What someone is shown who tried an app that they look after (ticket 18). Whoever knows what came of
//! it has it drawn here, so that it looks like the rest.

use askama::Template;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use hallkeep_core::{
    Compared, Missing, Reason, SamlNameFrom, SamlNaming, SamlSigned, SamlSource, SamlStop,
    TriedThrough,
};

use crate::assets;
use crate::pages::show;
use crate::problem::{self, Problem, protect};

/// Said alike of an app that is another organization's and of one that does not exist.
static NOT_TO_TRY: problem::Told = problem::Told {
    status: StatusCode::NOT_FOUND,
    code: "app_not_to_try",
    title: "There is no app here that you can try",
    detail: "An app is tried by an owner, admin, helper or auditor of the organization that it belongs to, signed in as that organization asks for. If you are one of them, look at the link: \"hallkeep try APP\" prints the right one.",
};

impl Problem {
    pub fn not_to_try() -> Self {
        Self::Told {
            told: &NOT_TO_TRY,
            reference: None,
        }
    }
}

impl ByRequest {
    /// What an app asks of everybody beside the access that they need.
    fn others(&self, app: &str) -> String {
        let mut asks = Vec::new();
        if self.is_by_address {
            asks.push(format!(
                "if they have shown that their address is theirs and said that it may be told, since {app} knows people by it"
            ));
        }
        if self.dated.is_some() {
            asks.push(format!("if the clock of {app} is right"));
        }
        if self.asks_for_way {
            asks.push(format!("if they sign in the way that {app} asks for"));
        }
        if asks.is_empty() {
            return String::new();
        }
        format!(", {}", asks.join(", and "))
    }
}

#[derive(Template)]
#[template(path = "trial.html")]
pub struct TrialPage {
    /// The app's title, and its short name for commands.
    pub app: String,
    pub name: String,
    pub fault: Option<TrialFault>,
    /// Why the person would not get in as things are.
    pub refused: Option<Reason>,
    /// None when something is wrong with what the app asks for.
    pub told: Option<Told>,
    /// Whether this was the app's own request.
    pub is_its_own: bool,
    /// The request names an organization. One by SAML never does.
    pub is_named: bool,
    /// The organization that all of it is said of. None when the named one is not theirs.
    pub through: Option<TriedThrough>,
    pub not_asked: Option<NotAsked>,
    /// What there is to say of an app with SAML alone.
    pub saml: Option<ByRequest>,
}

/// They would have to choose an organization, and the app wants nobody to be asked.
pub struct NotAsked {
    /// How it says so.
    pub since: &'static str,
    /// What it is told in place of who they are.
    pub told: &'static str,
}

/// What the app would be told, and where.
pub enum Told {
    Oidc {
        address: String,
        id_token: Vec<(String, String)>,
        userinfo: Vec<(String, String)>,
        /// Whether it asks for an email address and there is none to tell.
        is_without_address: bool,
    },
    Saml(Box<InAnswer>),
}

impl Told {
    /// Whether the app's organization has an id for them already.
    fn has_an_id(id_token: &[(String, String)]) -> bool {
        id_token.iter().any(|(name, _)| name == "sub")
    }
}

/// How an app with SAML asks, and what stands in the way of whoever has access.
pub struct ByRequest {
    pub kept_out: Option<KeptOut>,
    /// When the app says that it made it, if it is older than one is answered. It is not held against it here.
    pub dated: Option<String>,
    pub is_answered_anyway: bool,
    pub asks_for_way: bool,
    /// Whether it knows people by their address.
    pub is_by_address: bool,
}

pub enum KeptOut {
    /// They did not sign in as the app asks. It says what would do.
    Way(String),
    Stop(SamlStop),
}

pub struct InAnswer {
    pub address: String,
    pub name: Option<String>,
    pub naming: SamlNaming,
    pub attributes: Vec<(String, SamlSource, Vec<String>)>,
    pub way: Option<String>,
    pub signed: SamlSigned,
    /// The fingerprint of the one that the app needs.
    pub certificate: String,
}

impl InAnswer {
    /// Said where there is no name to show.
    fn no_name(&self) -> &'static str {
        match self.naming.from {
            SamlNameFrom::PermanentId => "an id of our own, which is made when you first come",
            SamlNameFrom::Address => "nothing, since there is no address of yours to tell",
        }
    }

    /// Said where there is nothing to tell. Such an attribute is not in the answer.
    fn nothing(from: &SamlSource) -> &'static str {
        match from {
            SamlSource::PermanentId => "made when you first come",
            _ => "left out, since there is nothing to tell",
        }
    }

    /// As the standard calls it.
    fn kind(&self) -> &'static str {
        self.naming.format.in_the_standard()
    }

    fn is_without_address(&self) -> bool {
        let mut attributes = self.attributes.iter();
        attributes.any(|(_, from, told)| *from == SamlSource::Address && told.is_empty())
    }

    fn signed(&self) -> &'static str {
        match self.signed {
            SamlSigned::Both => {
                "The answer is signed, and what it says of you once more by itself."
            }
            SamlSigned::Answer => "The answer is signed as a whole.",
            SamlSigned::Assertion => {
                "What it says of you is signed (Assertion), and not the answer around it."
            }
        }
    }
}

/// What is wrong with what the app asks for.
pub struct TrialFault {
    /// None where the log has no name for it.
    pub code: Option<&'static str>,
    pub detail: String,
    pub sent: Option<String>,
    pub allowed: Vec<String>,
    pub compared: Option<Compared>,
}

impl TrialPage {
    pub fn answer(&self) -> Response {
        match show(self) {
            Ok(mut page) => {
                protect(page.headers_mut());
                page
            }
            Err(problem) => problem.answer(&HeaderMap::new()),
        }
    }

    fn kept_out(&self) -> Option<&KeptOut> {
        self.saml.as_ref()?.kept_out.as_ref()
    }

    fn is_kept_out(&self) -> bool {
        self.kept_out().is_some() || self.not_asked.is_some()
    }

    /// As the app dates its request, which is past.
    fn dated(&self) -> Option<&String> {
        self.saml.as_ref()?.dated.as_ref()
    }

    /// The one that asks something of them.
    fn organization(&self) -> &str {
        let through = self.through.as_ref();
        through.map_or("Your organization", |through| &through.title)
    }

    /// Through which organization they come, as a sentence or two.
    fn way_in(&self) -> Option<String> {
        let TriedThrough { title, choices, .. } = self.through.as_ref()?;
        let app = &self.app;
        if choices.is_empty() {
            return Some(format!("This is said of you as somebody of {title}."));
        }
        let all = choices.join(", ");
        let asked = self.not_asked.as_ref().map_or_else(
            || "are asked each time which one it is".to_owned(),
            |NotAsked { since, told }| {
                format!(
                    "would have to choose one. {app} wants no page shown ({since}), so you are not asked, and it is told that you did not get in ({told})"
                )
            },
        );
        Some(format!(
            "You have access through more than one organization ({all}), and {asked}. What is said here is so for {title}."
        ))
    }

    /// Whether an explanation finds by itself what is in the way. It is asked of the app's own organization, and knows
    /// nothing of what another one has or asks for.
    fn is_explained(&self) -> bool {
        let is_own = self.through.as_ref().is_none_or(|through| through.is_own);
        match &self.refused {
            Some(Reason::AppOff) => true,
            Some(_) => is_own,
            None => is_own && matches!(self.kept_out(), Some(KeptOut::Stop(_))),
        }
    }

    /// What is in their way beside the access that they need.
    fn also(&self) -> Option<String> {
        let app = &self.app;
        Some(match self.kept_out()? {
            KeptOut::Way(what) => what.clone(),
            KeptOut::Stop(SamlStop::ToldTooMuch) => format!(
                "With all your groups and roles, what {app} is told of you is longer than an app takes. Whoever manages {app} can have it told of fewer."
            ),
            KeptOut::Stop(SamlStop::AddressNeeded) => format!(
                "{app} knows people by their address, and has none of yours. Look at the page \"How you sign in\": nothing has shown yet that the address which {} has of you is yours, or you have not said there that it is.",
                self.organization()
            ),
            KeptOut::Stop(SamlStop::NameOfSomeoneElse { was, elsewhere }) => {
                let mut whose: Vec<_> = was.iter().map(|one| one.name.as_str()).collect();
                if *elsewhere {
                    whose.push("somebody of another organization");
                }
                let whose = if whose.is_empty() {
                    "somebody else".to_owned()
                } else {
                    whose.join(" and ")
                };
                format!(
                    "What {app} would call you is what it calls {whose}. So you would open what is not yours, and are not let in until somebody says whose it is."
                )
            }
        })
    }

    fn assets(&self) -> &'static str {
        assets::version()
    }

    fn title(&self) -> String {
        let app = &self.app;
        match (&self.fault, &self.refused) {
            (Some(_), _) => format!("{app} is not set up right yet"),
            (None, Some(_)) => format!("{app} does not open for you yet"),
            (None, None) if self.is_kept_out() => {
                format!("{app} does not open for you yet")
            }
            (None, None) if self.dated().is_some() => {
                format!("{app} opens for you if its clock is right")
            }
            (None, None) => format!("{app} opens for you"),
        }
    }

    /// Whether they would get in, and why not. A reason that is new does not compile before it has its
    /// words.
    fn you(&self) -> String {
        let app = &self.app;
        let Some(reason) = &self.refused else {
            let told = if self.fault.is_some() {
                "You are signed in, and nothing else is in your way."
            } else if self.is_kept_out() || self.dated().is_some() {
                "You are signed in, and have access."
            } else {
                "You are signed in, and you get in."
            };
            return told.to_owned();
        };
        match reason {
            Reason::Disabled => "You are disabled in this whole Hallkeep.".to_owned(),
            Reason::AppOff => format!("{app} is turned off."),
            Reason::NotAMember if self.is_named => {
                format!("{app} names an organization that is not yours, or that it is not open to.")
            }
            Reason::NotAMember => format!("{app} is not open to your organization."),
            Reason::Ended => "Your membership has ended.".to_owned(),
            Reason::NoAccess => {
                format!("You look after {app}, and you were not given access to it.")
            }
            Reason::ProofMissing(missing) => match missing {
                Missing::SignIn => "You signed in too long ago.".to_owned(),
                Missing::AnotherWay | Missing::Method(_) => {
                    format!("{} asks for another way to sign in.", self.organization())
                }
                Missing::SecondStep => {
                    format!("{} asks for a second step.", self.organization())
                }
            },
        }
    }

    /// What everyone else meets.
    fn others(&self) -> String {
        let app = &self.app;
        if self.fault.is_some() {
            return "They meet the same. Nobody gets in before it is mended.".to_owned();
        }
        match &self.refused {
            Some(Reason::AppOff) => {
                format!("Nobody gets in. They read that {app} is turned off.")
            }
            Some(Reason::NotAMember) => {
                "Nobody of your organization gets in. They read that they do not have access."
                    .to_owned()
            }
            Some(Reason::Disabled | Reason::Ended | Reason::NoAccess | Reason::ProofMissing(_))
            | None => {
                let more = self.saml.as_ref().map(|saml| saml.others(app));
                let more = more.unwrap_or_default();
                format!(
                    "Whoever was given access gets in{more}. Everyone else reads that they do not have access to {app}."
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::compare;

    use super::*;

    fn page(fault: Option<TrialFault>, refused: Option<Reason>) -> String {
        let one = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let page = TrialPage {
            app: "Wiki <b>".to_owned(),
            name: "wiki".to_owned(),
            told: fault.is_none().then(|| Told::Oidc {
                address: "https://wiki.example.com/callback".to_owned(),
                id_token: vec![one("sub", "0193")],
                userinfo: vec![one("name", "<script>")],
                is_without_address: false,
            }),
            fault,
            refused,
            is_its_own: false,
            is_named: false,
            through: Some(through(&[])),
            not_asked: None,
            saml: None,
        };
        page.render().unwrap()
    }

    fn through(choices: &[&str]) -> TriedThrough {
        TriedThrough {
            title: "North <wind>".to_owned(),
            is_own: true,
            choices: choices.iter().map(|&one| one.to_owned()).collect(),
        }
    }

    #[test]
    fn the_title_says_what_came_of_it() {
        let opens = page(None, None);
        assert!(
            opens.contains("<h1>Wiki &#60;b&#62; opens for you</h1>"),
            "{opens}"
        );
        assert!(opens.contains("&#60;script&#62;") && !opens.contains("<script>"));
        for reason in [
            Reason::Disabled,
            Reason::AppOff,
            Reason::NotAMember,
            Reason::Ended,
            Reason::NoAccess,
            Missing::SignIn.into(),
            Missing::AnotherWay.into(),
            Missing::SecondStep.into(),
        ] {
            let refused = page(None, Some(reason));
            assert!(refused.contains("does not open for you yet"));
            assert!(refused.contains("hallkeep explain --person"));
        }
    }

    #[test]
    fn two_addresses_stand_below_each_other() {
        let right = "https://wiki.example.com/callback".to_owned();
        let fault = TrialFault {
            code: Some("redirect_address"),
            detail: "This redirect_uri is not one of the app's.".to_owned(),
            sent: Some("https://wiki.example.com/callback/".to_owned()),
            compared: compare(
                "https://wiki.example.com/callback/",
                std::slice::from_ref(&right),
                false,
            ),
            allowed: vec![right],
        };
        let said = page(Some(fault), Some(Reason::NoAccess));
        assert!(said.contains("is not set up right yet"));
        assert!(said.contains("a slash at the end"), "{said}");
        assert!(said.contains("Nobody gets in before it is mended"));
        assert!(!said.contains("would be told"), "{said}");
    }

    fn by_saml(kept_out: Option<KeptOut>, refused: Option<Reason>) -> String {
        of_saml(kept_out, refused).render().unwrap()
    }

    fn of_saml(kept_out: Option<KeptOut>, refused: Option<Reason>) -> TrialPage {
        let told = InAnswer {
            address: "https://wiki.example.com/acs?a=1&b=2".to_owned(),
            name: Some("<script>".to_owned()),
            naming: SamlNaming {
                format: hallkeep_core::SamlNameFormat::Email,
                from: SamlNameFrom::Address,
                within: Some("<within>".to_owned()),
                meant_for: Some("<meant>".to_owned()),
            },
            attributes: vec![
                (
                    "<name>".to_owned(),
                    SamlSource::Groups,
                    vec!["<group>".to_owned()],
                ),
                ("mail".to_owned(), SamlSource::Address, Vec::new()),
            ],
            way: None,
            signed: SamlSigned::Assertion,
            certificate: "AB:CD".to_owned(),
        };
        TrialPage {
            app: "Wiki".to_owned(),
            name: "wiki".to_owned(),
            fault: None,
            refused,
            told: Some(Told::Saml(Box::new(told))),
            is_its_own: true,
            is_named: false,
            through: Some(through(&[])),
            not_asked: None,
            saml: Some(ByRequest {
                kept_out,
                dated: None,
                is_answered_anyway: false,
                asks_for_way: true,
                is_by_address: true,
            }),
        }
    }

    /// Each of these would be "opens for you" beside something that keeps them out, or can.
    #[test]
    fn what_is_not_known_or_depends_on_a_choice_is_said() {
        let said = |page: &TrialPage| page.render().unwrap();
        let mut page = of_saml(None, None);
        assert!(said(&page).contains("This is said of you as somebody of North &#60;wind&#62;."));
        page.through = Some(through(&["North <wind>", "South"]));
        let asked = said(&page);
        for part in [
            "<h1>Wiki opens for you</h1>",
            "(North &#60;wind&#62;, South), and are asked",
            "is so for North &#60;wind&#62;.",
        ] {
            assert!(asked.contains(part), "{part}: {asked}");
        }
        page.not_asked = Some(NotAsked {
            since: "IsPassive",
            told: "NoPassive",
        });
        let unasked = said(&page);
        assert!(unasked.contains("does not open for you yet") && unasked.contains("(NoPassive)"));
        assert!(!unasked.contains("you get in."), "{unasked}");

        let mut page = of_saml(None, None);
        if let Some(saml) = &mut page.saml {
            saml.dated = Some("6 January 2027 at 23:30 UTC".to_owned());
        }
        let old = said(&page);
        for part in [
            "<h1>Wiki opens for you if its clock is right</h1>",
            "Wiki dated it 6 January 2027 at 23:30 UTC",
            "its clock is wrong, and nobody gets in",
            "if the clock of Wiki is right",
        ] {
            assert!(old.contains(part), "{part}: {old}");
        }
        assert!(!old.contains("you get in."), "{old}");
        page.refused = Some(Missing::SecondStep.into());
        let refused = said(&page);
        assert!(refused.contains("hallkeep explain --person"));
        page.through = Some(TriedThrough {
            is_own: false,
            ..through(&[])
        });
        assert!(!said(&page).contains("hallkeep explain --person"));
        assert!(refused.contains("does not open for you yet"));
        assert!(refused.contains("North &#60;wind&#62; asks for a second step"));
    }

    #[test]
    fn what_an_app_with_saml_would_be_told_is_text() {
        let said = by_saml(None, None);
        assert!(said.contains("<h1>Wiki opens for you</h1>"), "{said}");
        for part in ["script", "within", "meant", "name", "group"] {
            assert!(
                said.contains(&format!("&#60;{part}&#62;")),
                "{part}: {said}"
            );
            assert!(!said.contains(&format!("<{part}>")), "{part}: {said}");
        }
        assert!(said.contains("It asks for your email address too"));
        assert!(
            said.contains(
                "Wiki knows people by it, and if they sign in the way that Wiki asks for."
            )
        );
    }

    /// One that is not said would leave the title at "opens for you" beside a door that is shut.
    #[test]
    fn whatever_keeps_somebody_out_is_in_the_title_and_below() {
        let holder = |name: &str| hallkeep_core::SamlIdHolder {
            id: hallkeep_core::MembershipId::new(),
            name: name.to_owned(),
            left_at: None,
            at: None,
        };
        let of = |was, elsewhere| KeptOut::Stop(SamlStop::NameOfSomeoneElse { was, elsewhere });
        for (kept_out, says, is_explained) in [
            (
                KeptOut::Way("Use a passkey.".to_owned()),
                "Use a passkey.",
                false,
            ),
            (
                KeptOut::Stop(SamlStop::ToldTooMuch),
                "longer than an app takes",
                true,
            ),
            (
                KeptOut::Stop(SamlStop::AddressNeeded),
                "has none of yours",
                true,
            ),
            (of(Vec::new(), false), "it calls somebody else.", true),
            (
                of(vec![holder("<Kim>")], true),
                "it calls &#60;Kim&#62; and somebody of another organization.",
                true,
            ),
        ] {
            let said = by_saml(Some(kept_out), None);
            assert!(said.contains("does not open for you yet"), "{said}");
            assert!(said.contains(says), "{says}: {said}");
            assert!(said.contains("once you get in") && !said.contains("and you get in"));
            assert_eq!(said.contains("hallkeep explain --person"), is_explained);
        }
        let both = by_saml(
            Some(KeptOut::Stop(SamlStop::ToldTooMuch)),
            Some(Reason::NoAccess),
        );
        assert!(both.contains("were not given access") && both.contains("longer than an app"));
    }
}

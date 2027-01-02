//! What each page shows. The words are in `templates/`.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use askama::Template;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use hallkeep_core::{
    AskedState, CodeFor, ConnectedAccount, Has, Home, Look, Method, Next, OfApp, OutsideButton,
    OwnAddress, OwnKey, OwnMeans, OwnSession, OwnSessions, Preview, RecoveryNeeds, SessionId,
    SetUp, Show, ToShow,
};

use crate::asking::Ask;
use crate::assets;
use crate::coming::WayOut;
use crate::means::in_form;
use crate::problem::{Problem, protect};
use crate::setup::Fields;
use crate::sign_in::Asked;
use crate::site::Here;
use crate::when::{When, day, moment};

/// The last line of the question on a page of the way in: whose sign-in this is. All of it is
/// Hallkeep's: no organization writes it, and nothing in it comes from what the browser sends with the
/// request, such as a `Host`.
#[derive(Clone, Debug)]
pub struct Line {
    /// This server's address as it was stored, without its scheme.
    pub at: String,
    /// The app that the sign-in is for, when it is for one.
    pub by: Option<AskedBy>,
}

impl Line {
    /// The line and the look of a page on the way to `app`, of which `of` says whose it is.
    pub fn and_look(issuer: &str, app: &str, of: Option<OfApp>) -> (Self, Look) {
        let Way { by, look, .. } = Way::to(app, of);
        (
            Self {
                by,
                ..Self::at(issuer)
            },
            look,
        )
    }

    pub fn at(issuer: &str) -> Self {
        let at = issuer.split_once("://").map_or(issuer, |(_, host)| host);
        Self {
            at: at.to_owned(),
            by: None,
        }
    }
}

/// An app that asked for a sign-in, and the organization that it belongs to.
#[derive(Clone, Debug)]
pub struct AskedBy {
    pub app: String,
    pub owner: String,
}

/// Where a page of the way in leads, and how it looks.
#[derive(Clone, Debug, Default)]
pub struct Way {
    /// The app that asked for the sign-in, when one did.
    pub by: Option<AskedBy>,
    pub look: Look,
    /// The title of the organization whose look it is, under which its line of text is said.
    pub owner: String,
}

impl Way {
    /// The way to `app`, of which `of` says whose it is and how it looks.
    pub fn to(app: &str, of: Option<OfApp>) -> Self {
        let Some(OfApp { owner, look }) = of else {
            return Self::default();
        };
        let app = app.to_owned();
        Self {
            by: Some(AskedBy {
                app,
                owner: owner.clone(),
            }),
            look,
            owner,
        }
    }
}

/// What every page has.
pub struct Frame {
    /// The version in the addresses of the styles and the script.
    pub assets: &'static str,
    pub issuer: String,
    /// The place, as the person knows it.
    pub place: String,
    /// Goes back with everything the page sends.
    pub form: String,
    /// The page's button was pressed while its script was not there. It says so.
    pub script_lost: bool,
    /// Drawn on the pages that are a question and its answer.
    pub line: Line,
    /// None of it on a page that decides about Hallkeep itself, and none on a page that says what went
    /// wrong.
    pub look: Look,
    /// The title of the organization whose look it is.
    pub owner: String,
}

impl Frame {
    pub fn of(here: &Here) -> Self {
        Self {
            assets: assets::version(),
            issuer: here.site.issuer.clone(),
            place: here.site.title.clone(),
            form: here.form_token(),
            script_lost: false,
            line: Line::at(&here.site.issuer),
            look: Look::default(),
            owner: String::new(),
        }
    }

    /// The same page on `way`.
    pub fn on(mut self, way: Way) -> Self {
        self.set_way(way);
        self
    }

    /// The same page with a look that no way brought: that of an invitation, which is the app's over
    /// its owner's where it brings one, or that of the app that asks for signing out. `owner` is whose
    /// organization the page names with it.
    pub fn looking(mut self, look: &Look, owner: &str) -> Self {
        self.look = look.clone();
        owner.clone_into(&mut self.owner);
        self
    }

    pub fn set_way(&mut self, way: Way) {
        self.line.by = way.by;
        self.look = way.look;
        self.owner = way.owner;
    }

    /// For the page that answers a [`Posted`](crate::steps::Posted) form whose button needed it.
    pub fn without_script(here: &Here) -> Self {
        Self {
            script_lost: true,
            ..Self::of(here)
        }
    }
}

pub fn show(page: &impl Template) -> Result<Response, Problem> {
    let page = page.render().map_err(Problem::failed)?;
    Ok(Html(page).into_response())
}

/// A page that says what was wrong with what it was sent.
pub fn show_as(status: StatusCode, page: &impl Template) -> Result<Response, Problem> {
    let mut response = show(page)?;
    *response.status_mut() = status;
    Ok(response)
}

/// Between a form and the app that it leads to.
#[derive(Template)]
#[template(path = "going_on.html")]
pub struct GoingOnPage {
    pub frame: Frame,
    /// The app's title.
    pub app: String,
    pub to: String,
}

#[derive(Template)]
#[template(path = "setup.html")]
pub struct SetupPage {
    pub frame: Frame,
    pub link: String,
    pub typed: Fields,
}

/// What a form was refused for, above its fields.
pub struct Wrong {
    pub title: &'static str,
    pub detail: &'static str,
    pub reference: Option<String>,
}

/// Asks somebody for the address to send a link to.
#[derive(Template)]
#[template(path = "ask_recovery.html")]
pub struct AskRecoveryPage {
    pub frame: Frame,
    pub asked: Asked,
    pub address: String,
    pub sends_mail: bool,
    pub wrong: Option<Cow<'static, str>>,
}

#[derive(Template)]
#[template(path = "recovery_asked.html")]
pub struct RecoveryAskedPage {
    pub frame: Frame,
}

/// The keys for agents that go back to someone who recovers.
pub struct KeysShown {
    pub count: usize,
    /// The agents that have them, each once.
    pub agents: Vec<String>,
}

impl KeysShown {
    /// So many names are read in one sentence. More are behind a click.
    const FEW: usize = 5;

    pub fn of(keys: &[OwnKey]) -> Self {
        let places: BTreeSet<_> = keys.iter().map(|key| &key.place).collect();
        let mut counted = BTreeMap::new();
        for key in keys {
            *counted.entry((&key.agent, &key.place)).or_insert(0) += 1;
        }
        let name = |((agent, place), count): ((&String, &String), i32)| {
            let mut name = agent.clone();
            if places.len() > 1 {
                name += &format!(" at {place}");
            }
            if count > 1 {
                name += &format!(" ({count} keys)");
            }
            name
        };
        Self {
            count: keys.len(),
            agents: counted.into_iter().map(name).collect(),
        }
    }

    pub fn are_few(&self) -> bool {
        self.agents.len() <= Self::FEW
    }

    pub fn said(&self) -> String {
        match self.count {
            1 => "1 key for an agent was made in your name".to_owned(),
            count => format!("{count} keys for agents were made in your name"),
        }
    }
}

/// An account at another server, in one line.
pub fn said_of(account: &ConnectedAccount) -> String {
    let (login, place) = (&account.login.name, &account.place);
    format!("{} through {login} at {place}", account.called())
}

#[derive(Template)]
#[template(path = "recover.html")]
pub struct RecoverPage {
    pub frame: Frame,
    pub link: String,
    pub name: String,
    /// What has to be shown beside the link before anything is set up.
    pub needs: Option<RecoveryNeeds>,
    /// Whether they had nothing to sign in with, so that nothing is asked of it.
    pub is_new: bool,
    pub keys: KeysShown,
    /// What they chose, on a page that lost its script.
    pub old: Option<bool>,
    pub takes_password: bool,
    /// The organizations that will take a passkey too.
    pub opens: Vec<String>,
    pub accounts: Vec<String>,
    pub wrong: Option<Wrong>,
}

#[derive(Template)]
#[template(path = "recover_password.html")]
pub struct RecoverPasswordPage {
    pub frame: Frame,
    pub link: String,
    /// What they type the password with. A browser keeps the two together.
    pub address: String,
    /// Whether the second step they have goes, since they did not show it.
    pub loses_step: bool,
    /// Whether they have a password, which this one takes the place of.
    pub had_password: bool,
    /// See [`RecoverPage::is_new`].
    pub is_new: bool,
    pub keys: KeysShown,
    pub accounts: Vec<String>,
    /// Whether what they had is to go on working, as far as they have said.
    pub old: Option<bool>,
    pub wrong: Option<&'static str>,
    pub wrong_old: Option<&'static str>,
}

#[derive(Template)]
#[template(path = "sign_in.html")]
pub struct SignInPage {
    pub frame: Frame,
    /// The title of the app they are on their way to.
    pub app: Option<String>,
    pub asked: Asked,
    pub signed_out: bool,
    /// Who is signed in, when that was not enough. Somebody else may sit there by now.
    pub name: Option<String>,
    /// They came by an outside login alone, and what they are about to do takes something of their own. With what that
    /// login is called, if it is still there.
    pub takes_own: Option<Option<String>>,
    /// What is asked for in place of the password that they have, and where they show it or set it up.
    pub instead: Option<(Next, String)>,
    /// Whether they have one, or may have one when it is not known who they are.
    pub has_passkey: bool,
    pub has_password: bool,
    /// Where they make a passkey, when they have none and it would do as well as what is asked for.
    pub new_passkey: Option<String>,
    pub outside: Vec<WayOut>,
    /// Those that would be there if they said when somebody signed in.
    pub without_time: Vec<OutsideButton>,
    /// They have shown all that they can by themselves, and what they are opening asks for one of these besides.
    pub is_shown: bool,
    pub takes_password: bool,
    pub takes_code: bool,
    /// The app takes people whom nobody invited.
    pub takes_new: bool,
    /// It is drawn for whoever changes the look, and nobody signs in on it.
    pub preview: bool,
}

/// The first page of a sign-in as it would look, by the template of the page itself: with no form token, no
/// request and no script, so that nothing on it is anybody's, and every link and form leading nowhere.
pub fn preview(of: &Preview) -> Result<String, askama::Error> {
    let by = of.app.clone().map(|app| AskedBy {
        app,
        owner: of.owner.clone(),
    });
    let frame = Frame {
        assets: assets::version(),
        issuer: of.issuer.clone(),
        place: of.place.clone(),
        form: String::new(),
        script_lost: false,
        line: Line::at(&of.issuer),
        look: Look::default(),
        owner: String::new(),
    };
    SignInPage {
        frame: frame.on(Way {
            by,
            look: of.look.clone(),
            owner: of.owner.clone(),
        }),
        app: of.app.clone(),
        asked: Asked::default(),
        signed_out: false,
        name: None,
        takes_own: None,
        instead: None,
        has_passkey: true,
        has_password: false,
        new_passkey: None,
        takes_password: false,
        takes_code: false,
        takes_new: false,
        outside: Vec::new(),
        without_time: Vec::new(),
        is_shown: false,
        preview: true,
    }
    .render()
    .map(|page| leading_nowhere(&page))
}

/// Where each link and form of the preview leads. A link without an address would not look like one.
const NOWHERE: &str = "about:invalid";

/// The page with the address of every link and form put to [`NOWHERE`]. What anybody wrote stands escaped in a
/// page, so no tag in it is theirs.
fn leading_nowhere(page: &str) -> String {
    let parts = page.split('<').map(|part| {
        let name = match part.split_whitespace().next() {
            Some("a") => " href=\"",
            Some("form") => " action=\"",
            _ => return part.to_owned(),
        };
        let Some((before, rest)) = part.split_once(name) else {
            return part.to_owned();
        };
        let after = rest.split_once('"').map_or("", |(_, after)| after);
        format!("{before}{name}{NOWHERE}\"{after}")
    });
    parts.collect::<Vec<_>>().join("<")
}

const BY_PASSWORD: &str = "Use your password";
const BY_CODE: &str = "Get a code by email";

impl SignInPage {
    fn asks_for_outside(&self) -> bool {
        self.is_shown && !self.outside.is_empty()
    }

    /// Whether nothing but a passkey helps somebody who may have lost it, so that the way back stands in the
    /// open.
    fn is_for_a_passkey(&self) -> bool {
        matches!(self.instead, Some((Next::Show(Show::Passkey), _)))
    }

    /// What the main button says and where it leads, when it is not for a passkey. It is something that they
    /// have and that is enough, or the nearest thing that gets them in. A passkey, for whoever may have one.
    fn main(&self) -> Option<(&'static str, String)> {
        let to = |path: &str| format!("{}{}", self.frame.issuer, self.asked.at(path));
        match &self.instead {
            Some((Next::Show(Show::Passkey), _)) => None,
            Some((next, address)) => Some((NoAccess::words(next).button, address.clone())),
            None if self.has_passkey => None,
            None if self.takes_password => Some((BY_PASSWORD, to("/sign-in/password"))),
            None if self.takes_code => Some((BY_CODE, to("/sign-in/code"))),
            None => None,
        }
    }

    /// Whether this stands under "Another way", and not on the main button already.
    fn is_other(&self, words: &str) -> bool {
        self.main().is_none_or(|(main, _)| main != words)
    }
}

#[derive(Template)]
#[template(path = "password.html")]
pub struct PasswordPage {
    pub frame: Frame,
    pub asked: Asked,
    /// Where "I cannot get in" leads.
    pub recover: String,
    pub address: String,
    pub wrong_address: Option<Cow<'static, str>>,
    pub wrong: Option<Wrong>,
}

#[derive(Template)]
#[template(path = "ask_code.html")]
pub struct AskCodePage {
    pub frame: Frame,
    pub asked: Asked,
    pub address: String,
    pub wrong: Option<Cow<'static, str>>,
}

/// Asks for the six digits of a letter.
#[derive(Template)]
#[template(path = "code.html")]
pub struct CodePage {
    pub frame: Frame,
    pub asked: Asked,
    pub send_to: String,
    pub purpose: CodeFor,
    /// What this browser typed on the page before, where the letter goes out in any case.
    pub to: Option<String>,
    /// Where another code is asked for.
    pub again: String,
    pub wrong: Option<Wrong>,
}

#[derive(Template)]
#[template(path = "second_step.html")]
pub struct SecondStepPage {
    pub frame: Frame,
    pub asked: Asked,
    pub send_to: String,
    pub wrong: Option<Wrong>,
}

#[derive(Template)]
#[template(path = "passkey.html")]
pub struct PasskeyPage {
    pub frame: Frame,
    pub asked: Asked,
    /// As it was typed, if it was.
    pub name: String,
}

#[derive(Template)]
#[template(path = "set_password.html")]
pub struct SetPasswordPage {
    pub frame: Frame,
    pub asked: Asked,
    pub address: String,
    pub has_one: bool,
    pub wrong: Option<&'static str>,
}

#[derive(Template)]
#[template(path = "set_second_step.html")]
pub struct SetSecondStepPage {
    pub frame: Frame,
    pub asked: Asked,
    /// Which secret the page shows.
    pub id: String,
    /// The dark squares of the picture, as the outline of a path.
    pub outline: String,
    pub side: i32,
    /// What the picture says, for an app on the device that the page is on.
    pub address: String,
    /// The secret, for whoever cannot use the picture.
    pub to_type: String,
    pub has_one: bool,
    /// Whether a passkey, which needs no second step, would let them in somewhere.
    pub takes_passkey: bool,
    pub wrong: Option<Wrong>,
}

/// The only time that recovery codes are shown.
#[derive(Template)]
#[template(path = "recovery_codes.html")]
pub struct RecoveryCodesPage {
    pub frame: Frame,
    pub codes: Vec<String>,
    /// Whether the second step was set up with them.
    pub is_new_step: bool,
    pub next: String,
}

/// In place of that page, when it is loaded again.
#[derive(Template)]
#[template(path = "codes_were_shown.html")]
pub struct CodesWereShownPage {
    pub frame: Frame,
    /// The codes that new ones would take the place of.
    pub replaces: String,
    pub next: String,
}

#[derive(Template)]
#[template(path = "ways_in.html")]
pub struct WaysInPage {
    pub frame: Frame,
    pub asked: Asked,
    /// What they have just done.
    pub said: Option<&'static str>,
    /// The day on which someone came back as them, when that was lately.
    pub recovered: Option<When>,
    pub takes_password: bool,
    pub takes_step: bool,
    pub sends_mail: bool,
    pub means: OwnMeans,
    pub accounts: Vec<ConnectedAccount>,
    pub signed_in: OwnSessions,
    /// Whether the console has something for them.
    pub has_console: bool,
    /// The session that the page is looked at in.
    pub current: SessionId,
}

impl WaysInPage {
    /// Which organizations take this, where not all of them do.
    fn taken(&self, method: Method) -> Option<String> {
        let (by, not_by) = self.means.taken_by(method)?;
        let not_by = listed(&not_by);
        Some(if by.is_empty() {
            format!("Not taken by {not_by}.")
        } else {
            format!("Taken by {}, but not by {not_by}.", listed(&by))
        })
    }

    /// Whether nothing else would let them in where this account does once its login is off, and a passkey could.
    fn is_the_only_way(&self, account: &ConnectedAccount) -> bool {
        let mut there = self.means.belongs_to.iter();
        let there = there.find(|row| row.organization == account.organization);
        let by_another = |one: &ConnectedAccount| {
            one.lets_in
                && one.organization == account.organization
                && one.login.id != account.login.id
        };
        account.lets_in
            && !self.accounts.iter().any(by_another)
            && there.is_some_and(|row| {
                row.rules.methods.contains(&Method::Passkey) && !self.means.has.can_meet(&row.rules)
            })
    }

    /// What organizations ask for that did not before, once this is all they have.
    fn asked_then(&self, left: Has) -> Vec<String> {
        let asks = self.means.asks_then(&left);
        let sentence = |(title, what)| {
            let what = match what {
                SetUp::Passkey => "set up a passkey",
                SetUp::Password => "set up a password",
                SetUp::SecondStep => "set up a second step",
                SetUp::Address => "show that your address is yours",
            };
            format!("{title} then asks you to {what} before it lets you in.")
        };
        asks.into_iter().map(sentence).collect()
    }

    /// Whether they are signed in anywhere but here.
    fn is_signed_in_elsewhere(&self) -> bool {
        let sessions = &self.signed_in.sessions;
        self.signed_in.has_more || sessions.iter().any(|one| one.id != self.current)
    }

    /// What they signed in with, where it is known.
    fn signed_in_with(session: &OwnSession) -> Option<&'static str> {
        session.signed_in_by.map(|by| match by {
            Method::Passkey => "a passkey",
            Method::Password => "your password",
            Method::EmailCode => "a code by email",
            Method::OutsideLogin => "your organization's own login",
            Method::OutsideLoginOfApp => "Google or GitHub",
        })
    }

    /// The apps that were opened from a session, and those of them that stay when it is signed out.
    fn opened(session: &OwnSession, staying: bool) -> Option<String> {
        let apps = session.apps.iter();
        let apps = apps.filter(|app| !staying || app.stays);
        let titles: Vec<&str> = apps.map(|app| app.title.as_str()).collect();
        (!titles.is_empty()).then(|| listed(&titles))
    }

    /// What signing out a session leaves: an app that was opened from it may go on.
    fn left_after(session: &OwnSession) -> Option<String> {
        Self::opened(session, false)?;
        let Some(staying) = Self::opened(session, true) else {
            // Of one whose time is up that is said already.
            let may = "Apps opened from it may go on until you sign out in them.";
            return session.is_open.then(|| may.to_owned());
        };
        let goes = match session.apps.iter().filter(|app| app.stays).count() {
            1 => "goes on by itself",
            _ => "go on by themselves",
        };
        let others = "The others may too, until you sign out in them.";
        Some(format!("{staying} {goes}. {others}"))
    }

    fn without_a_passkey(&self) -> Vec<String> {
        let has = self.means.has;
        self.asked_then(Has {
            passkeys: has.passkeys.saturating_sub(1),
            ..has
        })
    }

    fn without_password(&self) -> Vec<String> {
        self.asked_then(Has {
            password_since: None,
            ..self.means.has
        })
    }

    fn without_second_step(&self) -> Vec<String> {
        self.asked_then(Has {
            second_step: false,
            ..self.means.has
        })
    }

    fn replaces(&self) -> String {
        in_form(self.means.codes_made_at)
    }

    fn title(&self) -> String {
        let has = &self.means.has;
        let password = has.password_since.is_some() && has.address;
        let accounts = self.accounts.iter().filter(|one| one.lets_in).count();
        match has.passkeys + usize::from(password) + accounts {
            0 => "How you sign in".to_owned(),
            1 => "You have one way to sign in".to_owned(),
            count => format!(
                "You have {} ways to sign in",
                in_words(count).to_lowercase()
            ),
        }
    }
}

#[derive(Template)]
#[template(path = "apps.html")]
pub struct AppsPage {
    pub frame: Frame,
    /// The day on which someone came back as them, when that was lately.
    pub recovered: Option<When>,
    pub sends_mail: bool,
    pub home: Home,
    /// What they asked for and has not opened.
    pub asks: Vec<Ask>,
    /// Whether the page of an app that does not open has a button to ask.
    pub can_ask: bool,
}

fn shown_by(own: &OwnAddress) -> String {
    let titles: Vec<_> = own.shown_by.iter().map(|one| &one.title).collect();
    listed(&titles)
}

/// The same as ids, for the form that asks for a code: see [`crate::means::code::Named`].
fn ids_of(own: &OwnAddress) -> String {
    let shown_by = own.shown_by.iter();
    let ids: Vec<_> = shown_by.map(|one| one.organization.to_string()).collect();
    ids.join(",")
}

/// Such as "Northwind Dental, Lakeside Vet and Harbor Books".
pub fn listed<T: AsRef<str>>(names: &[T]) -> String {
    let names: Vec<_> = names.iter().map(AsRef::as_ref).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

fn in_words(count: usize) -> String {
    const WORDS: [&str; 13] = [
        "No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten",
        "Eleven", "Twelve",
    ];
    let word = WORDS.get(count);
    word.map_or_else(|| count.to_string(), |word| (*word).to_owned())
}

#[derive(Template)]
#[template(path = "no_access.html")]
pub struct NoAccessPage {
    pub frame: Frame,
    pub name: String,
    pub app: String,
    pub why: NoAccess,
    /// What an app that takes people whom nobody invited is to them.
    pub takes_people: Option<ToThem>,
    /// The titles of all that they belong to, whose admins asking goes to. None where the app named one.
    pub asks_in: Vec<String>,
    /// Whether they asked for it and were given access, so that it is something else that is missing.
    pub said_yes: bool,
    /// What the app will not be told, once it opens.
    pub to_show: Option<ToShow>,
    /// Where another way to sign in is what is missing, the outside logins that it can be.
    pub outside: Vec<WayOut>,
    /// None or one: their asking for this app.
    pub asks: Vec<Ask>,
    pub request: String,
    pub reference: String,
}

/// Asks whether an address is theirs that an organization shows.
#[derive(Template)]
#[template(path = "address.html")]
pub struct AddressPage {
    pub frame: Frame,
    pub asked: Asked,
    /// The organization's title.
    pub organization: String,
    pub address: String,
    /// The title of the app that they are on the way to.
    pub app: Option<String>,
    pub says_so: SaysSo,
}

impl AddressPage {
    /// Whether there is nothing that they could do about it here.
    fn is_only_way_on(&self) -> bool {
        matches!(self.says_so, SaysSo::ByTheOperator | SaysSo::NeedsHelp)
    }
}

/// What it takes to say that an address is theirs.
pub enum SaysSo {
    /// They have shown it before.
    AtOnce,
    ByCode,
    /// On this page.
    SignsInFirst(String),
    /// Nothing that they have is enough to be surely them.
    NeedsHelp,
    /// No mail is sent from here.
    ByTheOperator,
}

impl SaysSo {
    fn button(&self) -> Option<&'static str> {
        match self {
            Self::AtOnce => Some("Yes, it is mine"),
            Self::ByCode => Some("Send a code to it"),
            Self::SignsInFirst(_) | Self::NeedsHelp | Self::ByTheOperator => None,
        }
    }
}

/// The answer yes, where they asked.
#[derive(Template)]
#[template(path = "yes.html")]
pub struct YesPage {
    pub frame: Frame,
    pub name: String,
    pub app: String,
    pub opens_at: String,
}

impl ToThem {
    pub fn leads_on(&self) -> bool {
        matches!(self, Self::InTheirOwnWay { .. } | Self::SignUp { .. })
    }
}

/// How somebody whom nobody invited gets into an app that takes people, by who they are.
pub enum ToThem {
    /// Said to every session that has no sign-in of its own, whoever they are.
    InTheirOwnWay {
        at: String,
    },
    SignUp {
        at: String,
    },
    /// Only by the word of an admin of the organization that the app is from.
    ByOwner {
        title: String,
    },
    /// They belong where people come into.
    BelongsThere {
        title: String,
    },
    /// They did.
    WasThere {
        title: String,
    },
}

impl NoAccessPage {
    /// Whose admins they ask, said where they cannot sign up. Not whether the app is open there.
    fn whom_they_ask(&self) -> Option<String> {
        let is_said = self.takes_people.is_some() && !self.leads_on() && self.can_ask();
        (is_said && !self.asks_in.is_empty()).then(|| listed(&self.asks_in))
    }

    /// Whether another button than the one to ask leads on.
    fn leads_on(&self) -> bool {
        let to_them = self.takes_people.as_ref();
        to_them.is_some_and(ToThem::leads_on)
    }

    /// Whether the button to ask is here, which then is the one that leads on.
    fn can_ask(&self) -> bool {
        self.asks.iter().any(|ask| ask.may)
    }

    fn asks_for_outside(&self) -> bool {
        !self.can_ask() && !self.leads_on()
    }
}

/// Asks through which of their organizations someone opens an app. Whoever sends people to apps has
/// it drawn here, so that it looks like the rest.
#[derive(Template)]
#[template(path = "choose.html")]
pub struct ChoosePage {
    pub assets: &'static str,
    pub line: Line,
    pub look: Look,
    /// The app's title.
    pub app: String,
    /// The title of each organization, and where choosing it leads.
    pub choices: Vec<(String, String)>,
}

impl ChoosePage {
    /// `of` says whose the app is and how it looks, and `issuer` is this server's address.
    pub fn answer(
        issuer: &str,
        app: String,
        of: Option<OfApp>,
        choices: Vec<(String, String)>,
    ) -> Response {
        let assets = assets::version();
        let (line, look) = Line::and_look(issuer, &app, of);
        let page = show(&Self {
            assets,
            line,
            look,
            app,
            choices,
        });
        match page {
            Ok(mut page) => {
                protect(page.headers_mut());
                page
            }
            Err(problem) => problem.answer(&HeaderMap::new()),
        }
    }
}

/// What a person is told of [`hallkeep_core::Reason`]. Theirs to know is what to do, and not which
/// organization has or does not have them.
#[derive(Clone, PartialEq, Eq)]
pub enum NoAccess {
    NotGiven,
    AppOff,
    /// It was removed. Said to whoever still had a request for it, whoever they are and whatever they could
    /// open, as it is said of one that is off.
    AppGone,
    /// Something of theirs opens it, on the page that this leads to.
    Next(Next, String),
    AnotherProof,
}

impl AppsPage {
    /// Told only to somebody who signed in here themselves, as asking is: an outside login would learn what
    /// they had elsewhere.
    fn belongs_nowhere(&self) -> bool {
        self.can_ask && self.home.places.is_empty()
    }

    fn title(&self) -> String {
        let count = self.home.apps.len();
        let number = in_words(count);
        match count {
            0 => "No apps are open to you yet".to_owned(),
            1 => format!("{number} app is open to you"),
            _ => format!("{number} apps are open to you"),
        }
    }

    /// Those that they have not said to be theirs, for each organization that shows one.
    fn not_said(&self) -> Vec<&ToShow> {
        let all = self.home.to_show.iter();
        all.filter(|one| !one.is_said).collect()
    }

    /// Each other address once, whichever organizations show it.
    fn to_show(&self) -> Vec<&ToShow> {
        let mut seen = BTreeSet::new();
        let all = self.home.to_show.iter().filter(|one| one.is_said);
        all.filter(|one| seen.insert(one.address.to_ascii_lowercase()))
            .collect()
    }

    /// Such as "owner of Northwind Dental and member of Southwind Dental".
    fn places(&self) -> String {
        let places = self.home.places.iter();
        let places: Vec<_> = places
            .map(|place| format!("{} of {}", place.role.as_str(), place.organization))
            .collect();
        match places.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, before)) => format!("{} and {last}", before.join(", ")),
            None => String::new(),
        }
    }
}

/// The letter on an app's tile.
fn letter(title: &str) -> String {
    let first = title.chars().find(|letter| letter.is_alphanumeric());
    first.map_or_else(String::new, |letter| letter.to_uppercase().collect())
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{HomeApp, HomePlace, OrganizationId, OwnPlace, Role, Rules, RulesRow};
    use time::OffsetDateTime;

    use super::*;

    fn frame() -> Frame {
        Frame {
            assets: "",
            issuer: String::new(),
            place: String::new(),
            form: String::new(),
            script_lost: false,
            line: Line::at(""),
            look: Look::default(),
            owner: String::new(),
        }
    }

    fn page(apps: usize, places: &[(&str, Role)]) -> AppsPage {
        let place = |(organization, role): &(&str, Role)| HomePlace {
            id: hallkeep_core::OrganizationId::new(),
            organization: (*organization).to_owned(),
            role: *role,
        };
        let app = HomeApp {
            id: hallkeep_core::AppId::new(),
            title: "Wiki".to_owned(),
            launch_address: None,
        };
        AppsPage {
            frame: frame(),
            recovered: None,
            asks: vec![],
            can_ask: true,
            sends_mail: false,
            home: Home {
                look: hallkeep_core::Look::default(),
                recovered_at: None,
                to_show: vec![],
                name: "Robin".to_owned(),
                places: places.iter().map(place).collect(),
                apps: vec![app; apps],
            },
        }
    }

    #[test]
    fn an_app_is_named_on_the_page_that_goes_on_and_cannot_change_where_to() {
        let to = "https://login.example.com/oauth/continue?request=1&through=2";
        let page = GoingOnPage {
            frame: frame(),
            app: "\"><meta http-equiv='refresh' content='0;url=//evil.example'>;,".to_owned(),
            to: to.to_owned(),
        };
        let page = page.render().unwrap();
        let to = to.replace('&', "&#38;");
        assert_eq!(page.matches("<meta http-equiv").count(), 1, "{page}");
        assert!(page.contains(&format!("content=\"0;url={to}\">")), "{page}");
        assert!(page.contains(&format!("href=\"{to}\">")), "{page}");
    }

    /// Browsers send a form that says nothing else in the address, where logs keep it.
    #[test]
    fn a_form_that_needs_the_script_posts_to_its_own_page_without_it() {
        let templates = std::fs::read_dir("templates").unwrap();
        let mut found = 0;
        for template in templates {
            let path = template.unwrap().path();
            let page = std::fs::read_to_string(&path).unwrap();
            for form in page.split("<form").skip(1) {
                let (form, _) = form.split_once("</form>").unwrap();
                let (tag, inside) = form.split_once('>').unwrap();
                if !tag.contains("data-passkey=") {
                    continue;
                }
                found += 1;
                let of = |name: &str| {
                    let (_, value) = tag.split_once(&format!("{name}=\""))?;
                    value.split_once('"').map(|(value, _)| value)
                };
                assert_eq!(of("method"), Some("post"), "{path:?}");
                assert_eq!(of("action"), of("data-steps"), "{path:?}");
                let token = r#"<input type="hidden" name="form" value="{{ frame.form }}">"#;
                assert!(inside.contains(token), "{path:?}");
                // Which says what went wrong.
                let trouble = r#"{% include "trouble.html" %}"#;
                assert!(inside.contains(trouble), "{path:?}");
            }
        }
        assert_eq!(found, 9);
    }

    /// A template with all that it includes.
    fn whole(name: &str) -> String {
        let text = std::fs::read_to_string(format!("templates/{name}")).unwrap();
        let mut parts = text.split("{% include \"");
        let mut page = parts.next().unwrap().to_owned();
        for part in parts {
            let (included, rest) = part.split_once("\" %}").unwrap();
            page += &whole(included);
            page += rest;
        }
        page
    }

    /// Safari gives `autofocus` its focus late, also while somebody types elsewhere on the page by then. So it
    /// stands only where they can type nowhere else.
    #[test]
    fn no_page_takes_the_focus_from_whoever_has_begun_to_type() {
        let chosen = ["hidden", "checkbox", "radio"];
        let mut found = (0, 0);
        for template in std::fs::read_dir("templates").unwrap() {
            let name = template.unwrap().file_name().into_string().unwrap();
            let page = whole(&name);
            let tags = || page.split('<').skip(1);
            let is_typed = |tag: &&str| {
                let is_input = tag.starts_with("input")
                    && !chosen
                        .iter()
                        .any(|kind| tag.contains(&format!("type=\"{kind}\"")));
                is_input || tag.starts_with("textarea") || tag.starts_with("select")
            };
            let typed = tags().filter(is_typed).count();
            let others = tags().filter(|tag| tag.contains(" autofocus") && !is_typed(tag));
            if page.contains(" autofocus") {
                found.0 += 1;
                assert!(typed + others.count() == 1, "{name}: use data-focus");
            }
            if page.contains(" data-focus") {
                found.1 += 1;
                assert!(page.contains("/scripts/focus.js\""), "{name}");
            }
        }
        assert!(found.0 > 3 && found.1 > 3, "{found:?}");
    }

    #[test]
    fn keys_are_told_by_who_has_them_and_where_that_differs() {
        let key = |(agent, place): &(&str, &str)| OwnKey {
            agent: (*agent).to_owned(),
            place: (*place).to_owned(),
        };
        let shown = |keys: &[(&str, &str)]| {
            let keys = KeysShown::of(&keys.iter().map(key).collect::<Vec<_>>());
            (keys.count, keys.agents.join(", "))
        };
        let one = [("deploy", "A")];
        assert_eq!(shown(&one), (1, "deploy".to_owned()));
        let of_one_place = [("deploy", "A"), ("backup", "A"), ("deploy", "A")];
        let said = "backup, deploy (2 keys)".to_owned();
        assert_eq!(shown(&of_one_place), (3, said));
        let of_two = [("deploy", "A"), ("deploy", "B"), ("deploy", "B")];
        let said = "deploy at A, deploy at B (2 keys)".to_owned();
        assert_eq!(shown(&of_two), (3, said));
        // Five names are read in one sentence, and six are behind a click.
        let six = ["a", "b", "c", "d", "e", "f"].map(|agent| key(&(agent, "A")));
        assert!(KeysShown::of(&six[..5]).are_few());
        assert!(!KeysShown::of(&six).are_few());
    }

    fn ways_in(has: Has, places: &[(&str, &Rules)]) -> WaysInPage {
        let own = |(title, rules): &(&str, &Rules)| OwnPlace {
            title: (*title).to_owned(),
            rules: (*rules).clone(),
        };
        let row = |(_, rules): &(&str, &Rules)| RulesRow {
            organization: OrganizationId::new(),
            rules: (*rules).clone(),
        };
        WaysInPage {
            frame: frame(),
            asked: Asked::default(),
            said: None,
            recovered: None,
            takes_password: true,
            takes_step: true,
            sends_mail: true,
            means: OwnMeans {
                name: "Robin".to_owned(),
                has,
                passkeys: vec![],
                addresses: vec![],
                belongs_to: places.iter().map(row).collect(),
                places: places.iter().map(own).collect(),
                codes_made_at: None,
                recovered_at: None,
            },
            accounts: vec![],
            signed_in: OwnSessions::default(),
            has_console: false,
            current: SessionId::new(),
        }
    }

    #[test]
    fn the_ways_to_sign_in_are_counted_in_words() {
        for (passkeys, has_password, address, title) in [
            (0, false, true, "How you sign in"),
            // Without an address there is nothing to type it with.
            (0, true, false, "How you sign in"),
            (0, true, true, "You have one way to sign in"),
            (1, false, false, "You have one way to sign in"),
            (1, true, true, "You have two ways to sign in"),
            (2, true, true, "You have three ways to sign in"),
        ] {
            let has = Has {
                passkeys,
                password_since: has_password.then_some(OffsetDateTime::UNIX_EPOCH),
                address,
                ..Has::default()
            };
            assert_eq!(ways_in(has, &[]).title(), title, "{has:?}");
        }
    }

    /// Before something is removed they read which organization then asks for what.
    #[test]
    fn what_is_asked_for_afterwards_is_said_beside_each_button() {
        let all = Has {
            passkeys: 1,
            password_since: Some(OffsetDateTime::UNIX_EPOCH),
            second_step: true,
            recovery_codes: 3,
            address: true,
            gets_codes: true,
            to_show: false,
        };
        let rules = |methods: &[Method], second_step| {
            let mut rules = Rules::default();
            rules.methods = methods.iter().copied().collect();
            rules.second_step = second_step;
            rules
        };
        let usual = Rules::default();
        let (keys, words, codes) = (
            rules(&[Method::Passkey], false),
            rules(&[Method::Password], false),
            rules(&[Method::EmailCode], true),
        );
        let places = [("A", &usual), ("B", &keys), ("C", &words), ("D", &codes)];
        let page = ways_in(all, &places);
        let asks = |title: &str, what: &str| {
            vec![format!(
                "{title} then asks you to set up a {what} before it lets you in."
            )]
        };
        assert_eq!(page.without_a_passkey(), asks("B", "passkey"));
        assert_eq!(page.without_password(), asks("C", "password"));
        assert_eq!(page.without_second_step(), asks("D", "second step"));
        let nothing: Vec<String> = Vec::new();
        let page = ways_in(all, &places[..1]);
        assert_eq!(page.without_a_passkey(), nothing);
        assert_eq!(page.without_password(), nothing);
        assert_eq!(page.without_second_step(), nothing);
    }

    #[test]
    fn the_apps_are_counted_in_words() {
        for (count, title) in [
            (0, "No apps are open to you yet"),
            (1, "One app is open to you"),
            (2, "Two apps are open to you"),
            (12, "Twelve apps are open to you"),
            (13, "13 apps are open to you"),
        ] {
            assert_eq!(page(count, &[]).title(), title);
        }
    }

    /// Whoever runs an outside login could come as them, and would learn that they are nowhere else.
    #[test]
    fn only_whoever_signed_in_here_is_told_that_they_belong_nowhere() {
        let mut nowhere = page(0, &[]);
        assert!(nowhere.belongs_nowhere());
        nowhere.can_ask = false;
        assert!(!nowhere.belongs_nowhere());
        assert!(!page(0, &[("A", Role::Member)]).belongs_nowhere());
    }

    #[test]
    fn places_read_as_a_sentence() {
        let (a, b, c) = (("A", Role::Owner), ("B", Role::Member), ("C", Role::Admin));
        for (places, sentence) in [
            (&[][..], ""),
            (&[a], "owner of A"),
            (&[a, b], "owner of A and member of B"),
            (&[a, b, c], "owner of A, member of B and admin of C"),
        ] {
            assert_eq!(page(0, places).places(), sentence);
        }
    }

    #[test]
    fn a_tile_has_the_first_letter_there_is() {
        for (title, shown) in [("wiki", "W"), ("(new) CRM", "N"), ("東京", "東"), ("!", "")] {
            assert_eq!(letter(title), shown);
        }
    }
}

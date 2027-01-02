//! What a move from another login server would bring, person by person and app by app (ticket 36). An owner reads
//! it and says yes to it, and what is brought then comes out of it and out of nothing else. So it is the one thing
//! that the page, the print and the bringing are made of, and it holds no hash, no key and nothing worked out
//! from one.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::touches::Stands;
use crate::{AppId, Has, Method, Rules};

/// All of it, as it is kept for a day. People are named by their ids there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveList {
    /// [`Self::PAGE`] of whoever wrote it. It has no default: one that has none is older than all that are known.
    pub page: u16,
    /// Where it was read, such as `https://authentik.example.com`.
    pub from: String,
    pub release: String,
    pub people: BTreeMap<String, PersonComes>,
    pub stay: Vec<Stays>,
    /// Owners here whom an earlier run brought and whose password stays past its time, though nobody has used it.
    pub owners_wait: Vec<OwnerWaits>,
    pub came_before: Vec<CameBefore>,
    pub changed: ChangedThere,
    pub apps: Vec<AppComes>,
    /// What people had to pass there and do not here, each by somebody's word.
    pub let_past: Vec<LetPast>,
    /// How long a password that nobody has used here yet opens something.
    pub unused_days: u16,
    /// None when no database was read, so that nobody comes with a password.
    pub login: Option<LoginThere>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonComes {
    pub name: String,
    /// The one there.
    pub address: String,
    /// The one here, when they came before and it is another by now. Nothing takes the place of it.
    pub address_here: Option<String>,
    /// What they sign in as there.
    pub login: String,
    /// What they signed in as there when they came before, when it is another by now.
    pub login_here: Option<LoginHere>,
    /// What apps can know them by, by the kind of id. Only the kinds that some app uses.
    pub ids: BTreeMap<String, String>,
    pub comes_in: ComesIn,
    pub here: HereAlready,
}

/// An app that is told what somebody signs in as is told the one here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginHere {
    pub login: String,
    /// None when an owner's yes puts the one there in its place.
    pub stays: Option<WhyLoginStays>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyLoginStays {
    /// These apps were told it here, and keep under it what the person has in them.
    Told(Vec<AppHere>),
    /// Somebody else has the one there, or one that reads the same, and keeps it.
    Taken,
    /// They can change the one there themselves.
    TheyWriteIt,
}

/// An app by the names that it has here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppHere {
    /// None when it was removed.
    pub name: Option<String>,
    pub title: String,
}

/// Their password does not end by itself while no other owner counts as able to get in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerWaits {
    pub name: String,
    pub address: String,
}

/// Somebody who came before and does not come by this list, with what an app is told that they sign in as.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameBefore {
    pub name: String,
    pub address: String,
    pub login_here: String,
    /// The one there by now. None when they are not there any more, or are disabled: then nobody can hold the one
    /// here against it.
    pub login: Option<String>,
}

/// Whoever came from there and is here, as they were kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameFromThere {
    pub id_there: String,
    pub name: String,
    pub address: String,
    pub login: String,
}

/// How somebody gets in here for the first time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComesIn {
    Password(PasswordThere),
    PasswordAndDigits {
        password: PasswordThere,
        /// The number that authentik gave the app that shows the digits. Another app has another, also when somebody
        /// put it in the place of this one.
        app: i32,
    },
    /// An admin has to start it.
    Letter(WhyLetter),
}

/// Which password it is, without anything of the password.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordThere {
    pub rounds: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub set_at: OffsetDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyLetter {
    DatabaseNotRead,
    NoPassword,
    HashNotKnown,
    /// Something was asked for beside it that cannot come. The password alone would open here what it did not
    /// open there.
    Beside,
    DigitsDiffer,
    SeveralDigits,
    /// It was changed while all this was read.
    Changed,
}

impl WhyLetter {
    pub fn says(self) -> &'static str {
        match self {
            Self::DatabaseNotRead => "authentik's database was not read, so no password comes.",
            Self::NoPassword => "They have no password there.",
            Self::HashNotKnown => "Hallkeep cannot check the password that they have there.",
            Self::Beside => {
                "They are asked there for something beside the password that cannot come, such as a passkey."
            }
            Self::DigitsDiffer => {
                "They have an app that shows digits of another kind than Hallkeep asks for."
            }
            Self::SeveralDigits => {
                "They have more than one app that shows digits, and Hallkeep takes one."
            }
            Self::Changed => {
                "They changed something while this was read. If you look again, it can come."
            }
        }
    }
}

/// What it takes somebody who was brought to open their first app here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FirstDay {
    /// They sign in with what they have there.
    Opens,
    /// Without their password: with a code that is sent to their address.
    ByCode,
    /// They sign in with what they have there, show a code that is sent to their address, and set up a second
    /// step.
    SetsUpStep,
    /// The same, and it is a passkey or a password that they set up.
    SetsUpAnother,
    /// An admin has to have a letter sent to them first. In what it leads to they choose how they sign in.
    Letter,
    /// Everybody comes through the organization's own outside login.
    OutsideLogin,
    /// Neither does what they have help them here, nor can a letter be sent.
    Nothing,
}

impl ComesIn {
    /// By the rules of the organization that they come to.
    pub fn first_day(self, rules: &Rules, sends_mail: bool) -> FirstDay {
        if rules.fault().is_some() {
            return FirstDay::Nothing;
        }
        if rules.take_nothing_own() {
            return FirstDay::OutsideLogin;
        }
        let without = if sends_mail {
            FirstDay::Letter
        } else {
            FirstDay::Nothing
        };
        let (there, second_step) = match self {
            Self::Password(there) => (there, false),
            Self::PasswordAndDigits { password, .. } => (password, true),
            Self::Letter(_) => return without,
        };
        let has = Has {
            password_since: Some(there.set_at),
            second_step,
            address: true,
            gets_codes: sends_mail,
            ..Has::default()
        };
        match has.stands_with(rules) {
            Stands::Ready if rules.methods.contains(&Method::Password) => FirstDay::Opens,
            Stands::Ready => FirstDay::ByCode,
            Stands::SecondStep => FirstDay::SetsUpStep,
            Stands::AnotherWay => FirstDay::SetsUpAnother,
            Stands::NoWay => without,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HereAlready {
    No,
    /// They were a member before anything was moved, and keep all that they have.
    Member,
    /// An earlier run brought them, and they have not been here yet.
    Waits,
    /// An earlier run brought them, and they have been here.
    Came,
}

/// Somebody who does not come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stays {
    /// Their id there. None for whoever is disabled.
    pub person: Option<String>,
    pub name: String,
    pub login: String,
    pub address: Option<String>,
    pub why: WhyStays,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyStays {
    /// Somebody could have written another person's address there before anybody looked.
    WritesAddress,
    Locked,
    Disabled,
    NoAddress,
    /// They would be named here by something that no reader sees.
    UnseenLetters,
    SameLogin,
    AddressNotSaid,
    LeftHere,
    /// An earlier run brought them, and their membership has ended since.
    CameAndLeft,
    CameAsAnother,
}

impl WhyStays {
    /// What is so, to stand after a name.
    pub fn says(self) -> &'static str {
        match self {
            Self::WritesAddress => {
                "They can write their own address there, so it does not show whose it is."
            }
            Self::Locked => "Their password is locked there.",
            Self::Disabled => "They are disabled there.",
            Self::NoAddress => "They have no address there that Hallkeep takes.",
            Self::UnseenLetters => {
                "They sign in there with a name that has a letter in it which nobody sees."
            }
            Self::SameLogin => {
                "Somebody else signs in there with a name that reads the same, or came here with one, also if they left since."
            }
            Self::AddressNotSaid => {
                "A member here has this address, and it is not shown that it is theirs."
            }
            Self::LeftHere => "It is the address of a member here who left.",
            Self::CameAndLeft => "They came from there before, and have left here since.",
            Self::CameAsAnother => {
                "The member here with this address came as somebody else before."
            }
        }
    }

    pub fn fix(self) -> &'static str {
        match self {
            Self::WritesAddress => {
                "Turn that off in authentik: under System, Settings, or the attribute goauthentik.io/user/can-change-email of the person or of a group of theirs."
            }
            Self::Locked => "Unlock it there, if they are still with you.",
            Self::Disabled => "Nothing, if they left. Otherwise turn them on there.",
            Self::NoAddress => "Give them a working address there.",
            Self::UnseenLetters => "Give them another name to sign in with there.",
            Self::SameLogin => {
                "Give them another name to sign in with there. To end the other one here does not free theirs."
            }
            Self::AddressNotSaid => {
                "Ask them to sign in here and to say so, which takes a letter. If they typed it here themselves and you know that it is theirs, \"hallkeep vouch ADDRESS --yes\" does as well, at Hallkeep's own machine. Where an admin wrote it, only they can say so. Then look again."
            }
            Self::LeftHere => {
                "If they are to come back, or if somebody else has it now, invite them here. An app may take them for somebody new, and one that knows people by their address for whoever had it before."
            }
            Self::CameAndLeft => {
                "Nothing, if they are gone. Otherwise invite them here. An app may take them for somebody new."
            }
            Self::CameAsAnother => "See which of the two they are there, and disable the other.",
        }
    }

    /// Whether it is settled there, and an invitation here in place of that would make them somebody new to the
    /// apps.
    pub fn is_mended_there(self) -> bool {
        !matches!(
            self,
            Self::AddressNotSaid | Self::LeftHere | Self::CameAndLeft
        )
    }
}

/// Who wrote their own details there, as far back as it is still known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedThere {
    /// Nothing is known of what was before. None when nobody can say since when it is.
    #[serde(with = "time::serde::rfc3339::option")]
    pub since: Option<OffsetDateTime>,
    /// Of those who come, each once with the last time. The newest first.
    pub people: Vec<ChangedOwn>,
    /// Those of them who signed themselves up there, and so wrote their own address. The newest first.
    pub signed_up: Vec<ChangedOwn>,
    /// Those who come and were made there before anything is known. Nobody can tell of them whether they wrote
    /// their own address.
    pub before: Vec<String>,
    /// Those who come and wrote what they sign in as there themselves, or of whom nobody can tell.
    pub logins: BTreeSet<String>,
    /// Those among them of whom the log there says that they did.
    pub wrote_logins: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedOwn {
    pub person: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppComes {
    /// Its short name there.
    pub app: String,
    /// Its short name here, once it is here. A file brings it, but none brings one with SAML or a mere link.
    pub name: Option<String>,
    pub title: String,
    /// Of those who come, today.
    pub open_there: usize,
    /// Of those who come, once its file is applied.
    pub open_here: usize,
    /// Those who come and could open it there, and cannot here.
    pub only_there: Vec<String>,
    /// Those who come and cannot open it here, when they are few enough to be named.
    pub closed_to: Vec<String>,
    /// Why nobody can open it here. Empty when somebody may.
    pub shut: Vec<WhyShut>,
    pub ids: IdsOf,
    /// Whether it goes on being told what people signed in as there.
    pub tells_login: bool,
    /// Those of whom no id is kept, though they come. The app takes them for somebody new.
    pub without: BTreeMap<String, WhyNoId>,
    /// Those of `without` who cannot open it there, so that they have nothing in it, and those of whom an id was kept
    /// before.
    pub lose_nothing: BTreeSet<String>,
    /// Those who came before and of whom an id is kept that is not, or not surely, the one of today.
    pub kept_otherwise: Vec<KeptOtherwise>,
    /// Those whose id is kept though they may have written it there themselves. An owner has to say whether it is
    /// theirs.
    pub nobody_knows: Vec<String>,
    /// Until when no id is kept for it, where one is to come: it was open to another organization a short while ago.
    #[serde(default)]
    pub no_ids_until: Option<OffsetDateTime>,
    /// The same, for as long as it is open to another one: nobody knows when that ends.
    #[serde(default)]
    pub open_to_others: bool,
    /// For so many of them no id is kept before that.
    #[serde(default)]
    pub lack_ids: usize,
    /// What is here under its short name, when nothing shows that it is the same app.
    #[serde(default)]
    pub perhaps_another: Option<PerhapsAnother>,
    /// What is here under its short name, when it is surely the same app and has another title.
    #[serde(default)]
    pub called_here: Option<CalledHere>,
}

/// An app that is here already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppBeside {
    pub id: AppId,
    pub title: String,
    pub by: SignsInBy,
}

/// The title of an app here, and the address by which it is the one there. One with SAML has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalledHere {
    pub title: String,
    pub at: Option<String>,
}

/// An app that was here before, beside the one there that has its short name. They share no address to which they
/// send people back, which is so of two apps, and also of one that moved to another address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerhapsAnother {
    /// Of the one here.
    pub id: AppId,
    /// What the one here is called.
    pub title: String,
    pub here: SignsInBy,
    pub there: SignsInBy,
    /// So many would get an id at the one here by this yes, but for whoever opened it from here already.
    pub get_ids: usize,
    /// Of so many one is kept there by now.
    pub kept: usize,
}

impl PerhapsAnother {
    /// Whether it makes a difference to anybody. Then an owner is asked, and a yes to the page is an answer.
    pub fn is_asked(&self) -> bool {
        self.get_ids + self.kept > 0
    }
}

/// How an app has people signed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignsInBy {
    /// By OpenID Connect, with these redirect addresses.
    Oidc(Vec<String>),
    /// Behind a proxy, at this host.
    FrontCheck(String),
    Saml,
}

impl SignsInBy {
    /// For somebody who knows the app by its address, to stand after what it is called.
    pub fn says(&self) -> String {
        const NAMED: usize = 3;
        match self {
            Self::Oidc(all) if all.is_empty() => {
                "has no whole address to which it sends people back".to_owned()
            }
            Self::Oidc(all) => {
                let some = all.iter().take(NAMED).map(String::as_str);
                let some = some.collect::<Vec<_>>().join(", ");
                let more = match all.len().saturating_sub(NAMED) {
                    0 => String::new(),
                    more => format!(" and {more} more"),
                };
                format!("sends people back to {some}{more}")
            }
            Self::FrontCheck(host) => {
                format!("is at {host}, behind a proxy that asks who somebody is")
            }
            Self::Saml => "signs people in by SAML".to_owned(),
        }
    }

    /// By what the one here is surely the one there: an address that both have. With SAML each is connected by hand
    /// and nothing is copied for it, so nothing is asked of it either, and there is no address.
    pub fn same_as(&self, there: &Self) -> Option<Option<&str>> {
        match (self, there) {
            (Self::Oidc(here), Self::Oidc(there)) => {
                let mut shared = here.iter().filter(|one| there.contains(one));
                let shared = shared.find(|one| !is_on_ones_own_machine(one))?;
                Some(Some(shared))
            }
            (Self::FrontCheck(here), Self::FrontCheck(there)) => {
                here.eq_ignore_ascii_case(there).then_some(Some(here))
            }
            (Self::Saml, Self::Saml) => Some(None),
            _ => None,
        }
    }

    /// The same text for the same, in whatever order the addresses come.
    fn in_one_line(&self) -> String {
        match self {
            Self::Oidc(all) => {
                let all: BTreeSet<_> = all.iter().map(String::as_str).collect();
                format!("oidc {}", Vec::from_iter(all).join(" "))
            }
            Self::FrontCheck(host) => format!("front_check {host}"),
            Self::Saml => "saml".to_owned(),
        }
    }
}

/// Programs on people's own machines have the same few addresses there, so one of these tells no two apart.
fn is_on_ones_own_machine(address: &str) -> bool {
    let url = url::Url::parse(address).ok();
    url.is_some_and(|url| match url.host() {
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost")
        }
        Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
        Some(url::Host::Ipv6(ip)) => ip.to_canonical().is_loopback() || ip.is_unspecified(),
        None => false,
    })
}

/// An id by which an app here is to know somebody, when authentik does not tell the app the same today. Whoever is
/// known by it could find somebody else's things.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptOtherwise {
    /// Their id there.
    pub person: String,
    pub name: String,
    pub address: String,
    pub id_here: String,
    /// What authentik tells the app of them today.
    pub id_there: Option<String>,
    /// Of whom authentik tells the app today what is kept here for them.
    pub now_of: Option<String>,
    /// The app was told of them by it already, or can have been, so it stays.
    pub told: bool,
    /// The next yes puts the one of today in its place.
    pub put_right: bool,
}

impl KeptOtherwise {
    /// Whether it is another one for sure. Otherwise nobody could hold it against what authentik tells.
    pub fn is_wrong(&self) -> bool {
        self.id_there.is_some() || self.now_of.is_some()
    }
}

/// An id that is kept here for somebody at an app, whoever it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptId {
    /// The app's short name here.
    pub app: String,
    /// None for whoever did not come from there.
    pub id_there: Option<String>,
    pub name: String,
    pub address: String,
    pub called: String,
    /// Whether they are still a member.
    pub is_here: bool,
    /// Whether the app was told of them by it, or can have been. Of an app that was ever open to others that is
    /// everybody.
    pub told: bool,
}

/// Each of these wants something that only one can have, beside whoever has it now, if it is somebody else. It is
/// free once that one lets go of it, and they do so only for what they want themselves. The answer is who cannot
/// have it: whoever waits for somebody who stays as they are, and whoever waits for one of those. Two who want
/// what the other has can both have it.
pub fn who_waits_in_vain<K: Ord + Copy>(wants: &BTreeMap<K, Option<K>>) -> BTreeSet<K> {
    let waits = wants.iter();
    let waits: BTreeMap<K, K> = waits
        .filter_map(|(one, holder)| Some(((*holder)?, *one)))
        .collect();
    let mut next: Vec<K> = waits
        .iter()
        .filter(|(holder, _)| !wants.contains_key(holder))
        .map(|(_, one)| *one)
        .collect();
    let mut in_vain = BTreeSet::new();
    while let Some(one) = next.pop() {
        if in_vain.insert(one) {
            next.extend(waits.get(&one));
        }
    }
    in_vain
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyShut {
    /// This flow there can turn people away on their way to it, and nobody has said yet that it may be left out.
    Flow(String),
    /// Another reason, to stand after "because".
    Other(String),
}

/// By what an app knows people.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdsOf {
    /// The kind of id, for everybody who comes.
    Kind(String),
    /// What somebody's code there makes, of those whom authentik was asked about.
    Each(BTreeMap<String, String>),
    /// None is kept for it at all.
    Nobody(WhyNoIds),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNoId {
    /// Somebody else has the same, or one that differs only in capitals.
    Alike,
    Invalid,
    /// It is made of something that they can write there, or wrote at some time. So it may be somebody else's.
    Written,
    /// The app is told what they sign in as, and they came before with another that stays. It would be told that one.
    CameWithAnotherLogin,
    /// It is kept here for somebody else.
    KeptForAnother,
}

impl WhyNoId {
    /// A name for programs, which never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::Alike => "id_alike_there",
            Self::Invalid => "app_person_id_invalid",
            Self::Written => "id_in_doubt",
            Self::CameWithAnotherLogin => "came_with_another_login",
            Self::KeptForAnother => "app_person_id_taken",
        }
    }

    /// What is so, to stand after a name.
    pub fn says(self) -> &'static str {
        match self {
            Self::Alike => {
                "Somebody else there has the same id, or one that differs only in capitals."
            }
            Self::Invalid => "What it knows them by has a letter that it cannot be told.",
            Self::Written => {
                "What it knows them by is something that they wrote themselves there, or can write."
            }
            Self::CameWithAnotherLogin => {
                "It is told what they sign in as, and they came before with another sign-in name."
            }
            Self::KeptForAnother => "What it knows them by is kept here for somebody else.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNoIds {
    /// It is a mere link, or is connected in a way that Hallkeep has not.
    NotConnected,
    Proxy,
    Saml,
    Fails,
    NobodyOpensIt,
    LoginCanChange,
    LoginNotTold,
}

impl WhyNoIds {
    /// None where there is nothing to look at.
    pub fn says(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Self::NotConnected | Self::NobodyOpensIt => return None,
            Self::Proxy => (
                "It hears of people from a proxy, by the headers that are named there.",
                "See which of them it knows people by before you move it.",
            ),
            Self::Saml => (
                "It uses SAML. Neither its connection comes nor what it calls each person.",
                "Add its SAML connection by hand, with \"hallkeep saml add\", and see what it calls people before you move it.",
            ),
            Self::Fails => (
                "authentik fails when it is asked what this app is told of people.",
                "Its own log says why. Mend that there, and look again.",
            ),
            Self::LoginCanChange => (
                "It knows people by what they sign in as there, or is told it, and some can write that themselves.",
                "Turn that off in authentik: under System, Settings, or the attribute goauthentik.io/user/can-change-username. Then look again. It does not take back what somebody wrote before: whoever did, by authentik's log, is named then.",
            ),
            Self::LoginNotTold => (
                "authentik does not say whether it is told what people sign in as there.",
                "Turn on \"Include claims in id_token\" at its provider there, and look again.",
            ),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetPast {
    pub flow: String,
    pub called: String,
    pub turns_away: Vec<String>,
    /// By their titles.
    pub apps: Vec<String>,
}

/// The login by which the database there was read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginThere {
    /// What everybody may do in that database beside reading.
    pub everybody_may: Vec<String>,
    pub has_no_end: bool,
}

impl IdsOf {
    /// The kind of id that is what they sign in as there.
    pub const LOGIN: &str = "user_username";

    /// Whether an id is made of what people are called, so that two of them can be changed for each other.
    pub(crate) fn is_made_of_names(&self) -> bool {
        match self {
            Self::Kind(kind) => kind == Self::LOGIN,
            // By somebody's code, of whatever that reads.
            Self::Each(_) => true,
            Self::Nobody(_) => false,
        }
    }

    pub(crate) fn is_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Kind(one), Self::Kind(other)) => one == other,
            (Self::Each(_), Self::Each(_)) => true,
            _ => false,
        }
    }
}

impl PersonComes {
    fn is_known_here_to(&self, app: &AppComes) -> bool {
        let stays = self
            .login_here
            .as_ref()
            .and_then(|here| here.stays.as_ref());
        match stays {
            Some(WhyLoginStays::Told(apps)) => {
                app.name.is_some() && apps.iter().any(|one| one.name == app.name)
            }
            _ => false,
        }
    }
}

impl MoveList {
    /// An app is told of everybody who came, also of whoever stays behind this time or is there no more.
    pub fn set_came_before(&mut self, came: Vec<CameFromThere>) {
        let logins = self.stay.iter();
        let logins: BTreeMap<_, _> = logins
            .filter_map(|one| Some((one.person.as_deref()?, one.login.as_str())))
            .collect();
        let others = came
            .into_iter()
            .filter(|one| !self.people.contains_key(&one.id_there));
        let others = others.filter_map(|one| {
            let login = logins.get(one.id_there.as_str()).copied();
            (login != Some(&*one.login)).then(|| CameBefore {
                name: one.name,
                address: one.address,
                login_here: one.login,
                login: login.map(ToOwned::to_owned),
            })
        });
        self.came_before = others.collect();
    }

    /// For which apps no id is kept before a time, or with none while they are open to others. That matters where one
    /// would come with this yes.
    pub fn set_no_ids_until(
        &mut self,
        until: &BTreeMap<String, Option<OffsetDateTime>>,
        kept: &[KeptId],
    ) {
        for at in 0..self.apps.len() {
            let Some(app) = self.apps.get(at) else { break };
            let Some((name, until)) = app.name.as_ref().and_then(|name| until.get_key_value(name))
            else {
                continue;
            };
            let have = kept.iter().filter(|one| one.app == *name);
            let have: BTreeSet<_> = have.filter_map(|one| one.id_there.as_deref()).collect();
            let ids = self.ids_of(app).into_keys();
            let lack = ids.filter(|who| !have.contains(who)).count();
            let comes = lack > 0;
            if let Some(app) = self.apps.get_mut(at) {
                app.no_ids_until = until.filter(|_| comes);
                app.open_to_others = comes && until.is_none();
                app.lack_ids = lack;
            }
        }
    }

    /// Marks each app whose short name is that of one here which may be another. `here` is by the short names here and
    /// `there` by those there. It comes after [`Self::set_ids_here`]. Whether an owner has read of one is not looked at:
    /// see [`Self::ask_no_more`].
    pub fn set_perhaps_another(
        &mut self,
        here: &BTreeMap<String, AppBeside>,
        there: &BTreeMap<String, SignsInBy>,
        kept: &[KeptId],
    ) {
        for at in 0..self.apps.len() {
            let Some(app) = self.apps.get(at) else { break };
            let found = app.name.as_ref().and_then(|name| here.get_key_value(name));
            let found = found.zip(there.get(&app.app));
            let (mut perhaps, mut called) = (None, None);
            if let Some(((name, here), there)) = found {
                if let Some(at) = here.by.same_as(there) {
                    called = (here.title.trim() != app.title.trim()).then(|| CalledHere {
                        title: here.title.clone(),
                        at: at.map(str::to_owned),
                    });
                } else {
                    let have = kept.iter().filter(|one| one.app == *name);
                    let have: BTreeSet<_> =
                        have.filter_map(|one| one.id_there.as_deref()).collect();
                    let ids = self.ids_of(app);
                    let new = ids.keys().filter(|who| !have.contains(*who)).count();
                    let others = app.kept_otherwise.iter().filter(|one| one.put_right);
                    perhaps = Some(PerhapsAnother {
                        id: here.id,
                        title: here.title.clone(),
                        // No id is kept for an app with SAML.
                        get_ids: match here.by {
                            SignsInBy::Saml => 0,
                            _ => new + others.count(),
                        },
                        here: here.by.clone(),
                        there: there.clone(),
                        kept: have.len(),
                    });
                }
            }
            if let Some(app) = self.apps.get_mut(at) {
                (app.perhaps_another, app.called_here) = (perhaps, called);
            }
        }
    }

    /// Each app here of which this asks whether it is the one there, with all that the question rests on. Once an owner
    /// has said yes to the page they have answered it, for as long as the text is the same.
    pub fn asks_whether_one(&self) -> impl Iterator<Item = (AppId, String)> {
        self.apps.iter().filter_map(|app| {
            let one = app.perhaps_another.as_ref().filter(|one| one.is_asked())?;
            let (here, there) = (one.here.in_one_line(), one.there.in_one_line());
            Some((one.id, [&self.from, &app.app, &*here, &*there].join("\n")))
        })
    }

    /// Leaves out what an owner has answered, for their page. `said` is what [`Self::asks_whether_one`] gave of a page
    /// that they said yes to.
    pub fn ask_no_more(&mut self, said: &BTreeMap<AppId, String>) {
        let asks = self.asks_whether_one();
        let over: BTreeSet<_> = asks
            .filter(|(id, asked)| said.get(id) == Some(asked))
            .map(|(id, _)| id)
            .collect();
        for app in &mut self.apps {
            app.perhaps_another
                .take_if(|one| one.is_asked() && over.contains(&one.id));
        }
    }

    /// Holds the ids that are kept here against those of today. The next yes puts right what no app was told.
    /// Whoever has one starts from nothing in no app, and nobody gets one that somebody else keeps.
    pub fn set_ids_here(&mut self, kept: &[KeptId]) {
        for at in 0..self.apps.len() {
            let Some(app) = self.apps.get(at) else { break };
            let mut otherwise = self.kept_otherwise(app, kept);
            let here = kept
                .iter()
                .filter(|one| Some(&one.app) == app.name.as_ref());
            let mut have = BTreeSet::new();
            let mut taken = BTreeMap::new();
            let mut told = BTreeSet::new();
            for one in here {
                have.extend(one.id_there.as_deref());
                taken.insert(one.called.to_ascii_lowercase(), one.id_there.as_deref());
                if one.told {
                    told.insert(one.id_there.as_deref());
                }
            }
            // Those who would get another one than they have, or a first one, each with who has it now.
            let wants = self.ids_of(app).into_iter().filter_map(|(person, id)| {
                let holder = taken.get(&id.to_ascii_lowercase()).copied();
                let gets = holder != Some(Some(person)) && !told.contains(&Some(person));
                gets.then_some((Some(person), holder))
            });
            // Whoever did not come from there is one among them who wants nothing.
            let wants: BTreeMap<Option<&str>, _> = wants.collect();
            let in_vain = who_waits_in_vain(&wants);
            let gets = |person: &str| {
                wants.contains_key(&Some(person)) && !in_vain.contains(&Some(person))
            };
            for one in &mut otherwise {
                one.put_right = gets(&one.person);
            }
            let without = in_vain.iter().filter_map(|one| *one);
            let without = without.filter(|person| !have.contains(person));
            let without: Vec<_> = without.map(ToOwned::to_owned).collect();
            let known = app.without.keys().filter(|one| have.contains(one.as_str()));
            let known: Vec<_> = known.cloned().collect();
            if let Some(app) = self.apps.get_mut(at) {
                app.kept_otherwise = otherwise;
                app.lose_nothing.extend(known);
                let without = without.into_iter();
                app.without
                    .extend(without.map(|one| (one, WhyNoId::KeptForAnother)));
            }
        }
    }

    /// Whom an app here is to know by something else than authentik tells it today, by their names. Whoever is
    /// there no more is right as they are, unless somebody else has theirs by now.
    pub fn kept_otherwise(&self, app: &AppComes, kept: &[KeptId]) -> Vec<KeptOtherwise> {
        let today = self.apps.iter().find(|one| one.app == app.app);
        let ids: BTreeMap<&str, &str> = match today.map(|app| &app.ids) {
            None | Some(IdsOf::Nobody(_)) => BTreeMap::new(),
            Some(IdsOf::Each(ids)) => ids.iter().map(|(who, id)| (&**who, &**id)).collect(),
            Some(IdsOf::Kind(kind)) => {
                let ids = self.people.iter();
                ids.filter_map(|(who, one)| Some((&**who, &**one.ids.get(kind)?)))
                    .collect()
            }
        };
        let is_told = !matches!(today.map(|app| &app.ids), None | Some(IdsOf::Nobody(_)));
        let whose = ids.iter().map(|(who, id)| (id.to_ascii_lowercase(), *who));
        let whose: BTreeMap<String, &str> = whose.collect();
        let stay = self.stay.iter().filter_map(|one| one.person.as_deref());
        let stay: BTreeSet<&str> = stay.collect();
        let here = kept
            .iter()
            .filter(|one| one.is_here && Some(&one.app) == app.name.as_ref());
        let otherwise = here.filter_map(|one| {
            let person = one.id_there.as_deref()?;
            let there = ids.get(person).copied();
            if there == Some(&*one.called) {
                return None;
            }
            let now_of = whose.get(&one.called.to_ascii_lowercase());
            let now_of = now_of.filter(|who| **who != person);
            let now_of = now_of.and_then(|who| self.people.get(*who));
            if is_told && there.is_none() && now_of.is_none() && !stay.contains(person) {
                return None;
            }
            Some(KeptOtherwise {
                person: person.to_owned(),
                name: one.name.clone(),
                address: one.address.clone(),
                id_here: one.called.clone(),
                id_there: there.map(ToOwned::to_owned),
                now_of: now_of.map(|one| one.name.clone()),
                told: one.told,
                put_right: false,
            })
        });
        let mut otherwise: Vec<_> = otherwise.collect();
        otherwise.sort_by(|one, other| (&one.name, &one.person).cmp(&(&other.name, &other.person)));
        otherwise
    }

    /// Which page an owner reads of this list. It is one more whenever the page names somebody or something that it
    /// did not before a yes: a yes to the one before brings nobody then.
    pub const PAGE: u16 = 5;

    /// Those that are told what people sign in as there, or of which that is not settled yet.
    pub fn told_logins(&self) -> impl Iterator<Item = &AppComes> {
        let unsettled = [WhyNoIds::LoginCanChange, WhyNoIds::LoginNotTold].map(IdsOf::Nobody);
        self.apps
            .iter()
            .filter(move |app| app.tells_login || unsettled.contains(&app.ids))
    }

    /// Whether an app is told of somebody who is here another sign-in name than theirs there, also after a yes to this
    /// list. Whoever is there no more counts: nobody can hold theirs against anything.
    pub fn is_told_another_login(&self, app: &AppComes) -> bool {
        let mut here = self.people.values();
        let stays =
            |one: &PersonComes| one.login_here.as_ref().is_some_and(|it| it.stays.is_some());
        app.tells_login && (!self.came_before.is_empty() || here.any(stays))
    }

    /// Who opened this app from here already, or has an account in it from here, by a sign-in name that is another
    /// at the old login by now. It goes on knowing them by the one here.
    pub fn knows_by_the_one_here<'a>(
        &'a self,
        app: &'a AppComes,
    ) -> impl Iterator<Item = &'a PersonComes> {
        self.people.values().filter(|one| one.is_known_here_to(app))
    }

    /// Who would find nothing any more in an app that they can open today.
    pub fn who_loses<'a>(
        &'a self,
        app: &'a AppComes,
    ) -> impl Iterator<Item = (&'a PersonComes, WhyNoId)> {
        let loses = app.without.iter();
        let loses = loses.filter(|(person, _)| !app.lose_nothing.contains(*person));
        let loses = loses.filter_map(|(person, why)| Some((self.people.get(person)?, *why)));
        loses.filter(|(person, _)| !person.is_known_here_to(app))
    }

    /// As whom an app knows each of those who come, by their ids there.
    pub fn ids_of<'a>(&'a self, app: &'a AppComes) -> BTreeMap<&'a str, &'a str> {
        let is_kept =
            |person: &str| self.people.contains_key(person) && !app.without.contains_key(person);
        match &app.ids {
            IdsOf::Nobody(_) => BTreeMap::new(),
            IdsOf::Each(ids) => ids
                .iter()
                .filter(|(person, _)| is_kept(person))
                .map(|(person, id)| (person.as_str(), id.as_str()))
                .collect(),
            IdsOf::Kind(kind) => self
                .people
                .iter()
                .filter(|(person, _)| is_kept(person))
                .filter_map(|(person, one)| Some((person.as_str(), one.ids.get(kind)?.as_str())))
                .collect(),
        }
    }
}

/// Somebody at the other server, as this one is asked whether it knows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedAbout {
    pub id_there: String,
    pub login: String,
    /// They can change it themselves.
    pub writes_login: bool,
    pub address: String,
}

/// Whom an organization finds when somebody would come. Whoever is new to it is not told of, also when their
/// address is somebody's in another organization (R43).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Meets {
    Here {
        already: HereAlready,
        /// The address that this organization has of them.
        address: String,
        /// What they signed in as there when they came before, when it is another by now.
        login: Option<LoginHere>,
    },
    Stays(WhyStays),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal: nobody is said to get in who has to set something up first, or who cannot at all.
    #[test]
    fn what_it_takes_on_the_first_day_goes_by_the_rules_and_the_mail() {
        use Method::*;
        let there = PasswordThere {
            rounds: 1,
            set_at: OffsetDateTime::UNIX_EPOCH,
        };
        let (alone, with_digits) = (
            ComesIn::Password(there),
            ComesIn::PasswordAndDigits {
                password: there,
                app: 1,
            },
        );
        let letter = ComesIn::Letter(WhyLetter::NoPassword);
        let rules = |methods: &[Method], second_step| Rules {
            methods: methods.iter().copied().collect(),
            second_step,
            ..Rules::default()
        };
        let usual = Rules::default();
        for (rules, comes_in, with_mail, without) in [
            (&usual, alone, FirstDay::SetsUpStep, FirstDay::Nothing),
            (&usual, with_digits, FirstDay::Opens, FirstDay::Opens),
            (&usual, letter, FirstDay::Letter, FirstDay::Nothing),
            (
                &rules(&[Password], false),
                alone,
                FirstDay::Opens,
                FirstDay::Opens,
            ),
            (
                &rules(&[Passkey], true),
                alone,
                FirstDay::Letter,
                FirstDay::Nothing,
            ),
            (
                &rules(&[Passkey], true),
                with_digits,
                FirstDay::Letter,
                FirstDay::Nothing,
            ),
            (
                &rules(&[EmailCode], false),
                alone,
                FirstDay::ByCode,
                FirstDay::Nothing,
            ),
            (
                &rules(&[OutsideLogin], true),
                alone,
                FirstDay::OutsideLogin,
                FirstDay::OutsideLogin,
            ),
            (
                &rules(&[], true),
                with_digits,
                FirstDay::Nothing,
                FirstDay::Nothing,
            ),
            (
                &Rules::unreadable(),
                with_digits,
                FirstDay::Nothing,
                FirstDay::Nothing,
            ),
        ] {
            let days = [true, false].map(|sends_mail| comes_in.first_day(rules, sends_mail));
            assert_eq!(days, [with_mail, without], "{rules:?} {comes_in:?}");
        }
    }
}

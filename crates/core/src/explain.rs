//! What happened on the way to an app, told step by step (ticket 18).
//!
//! Nothing here decides anything. Why someone did not get in is what [`decide_access`] and
//! [`decide_again`] said at the time, or what `oidc` found wrong with a request, as the audit log has
//! it. Whether they would get in now is asked of [`judge_opening`], which is the decision itself. What
//! is here says where on the way each of those reasons stands, and holds an address that an app sent
//! against the ones it has. Each `match` names every reason, so that a new one does not compile before
//! it has its place.
//!
//! [`decide_access`]: crate::decide_access
//! [`decide_again`]: crate::decide_again
//! [`judge_opening`]: crate::judge_opening

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::oidc::without_port;
use crate::{
    Acting, App, AppId, Change, Event, Holder, MembershipId, Mention, Missing, Named, Proven,
    Reason, Ref, RequestFault, Rules, SamlStop, Storage,
};

/// What `oidc` needs of the database to write it down, and the API to tell it.
pub trait Explains: Storage {
    /// What an organization's log has under a reference that somebody was shown. None when it has no
    /// sign-in under it: also when there is one that is another organization's, or nobody's.
    fn sign_in_by_reference(
        &self,
        by: &Acting,
        reference: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<SignInFound>, Self::Error>> + Send;

    /// The last that is known of a person on the way to an app, and what would come of it now.
    fn sign_in_of(
        &self,
        by: &Acting,
        person: MembershipId,
        app: &Ref<AppId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<SignInFound, Self::Error>> + Send;

    /// How signing in goes at each of these apps of the organization's own. One that is not its own is
    /// left out.
    fn app_standings(
        &self,
        by: &Acting,
        apps: &[AppId],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<HashMap<AppId, AppSignIns>, Self::Error>> + Send;
}

/// What is known of the sign-ins to an app, as its owner is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSignIns {
    pub standing: AppStanding,
    /// Whether anybody ever got in, however it was set then and however long ago that was.
    pub ever_worked: bool,
    /// Of the last that went wrong, for [`Explains::sign_in_by_reference`]. Beside an app that works it can
    /// be a request that anyone sent in its name.
    pub reference: Option<String>,
}

/// How signing in to an app goes. The latest that counts says it: that the app was given the tokens of a
/// sign-in, or that one that came with a code went wrong at the app ([`RequestFault::against_the_app`]).
/// What a stranger can send says nothing against an app that ever worked. An explanation goes by the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppStanding {
    /// Nobody has come to it.
    NeverTried,
    /// It gets people in as it is set now.
    Works(Works),
    /// Since then nobody got in.
    Stopped { since: OffsetDateTime },
    /// Nothing is known of it since it was last set in another way, or any more. None while somebody is on
    /// their way in for the first time.
    NotKnown(Option<NotKnown>),
}

/// Why it is not known whether an app gets people in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotKnown {
    /// Nobody of the organization got in since it was set in another way.
    Changed { at: OffsetDateTime },
    /// Somebody may have since, and that is gone from what is kept.
    LongAgo,
    /// Nothing came of so many sign-ins, one after the other, up to now.
    Unfinished { times: u32, since: OffsetDateTime },
}

/// What a fault that came with the code of a sign-in says against the app that sent it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgainstTheApp {
    /// It gets nobody in like this.
    AtOnce,
    /// It can be a page that was loaded a second time or left open. When it goes on so it can be the app, or
    /// somebody who sends people to it: so it is not known any more whether the app works.
    InARow,
    Nothing,
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplainFailure {}

/// What is known of a sign-in to an app. All of it is from one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInFound {
    /// None when only a question was asked and nothing was tried.
    pub attempt: Option<Attempted>,
    /// None when the app that asked is not known.
    pub app: Option<AppFound>,
    /// None when it is not known who it was, or not told: someone who came through another
    /// organization.
    pub person: Option<Named<MembershipId>>,
    /// Whether the app would open for the person now, if they proved all that is asked for, with their
    /// roles in it. None without a person or an app.
    pub opens: Option<Result<BTreeSet<String>, Reason>>,
    /// Asked by a person and an app: the last request in the name of the app that was wrong and of which
    /// nobody knows who sent it, when it is newer than the attempt. It is never taken for the person's.
    /// Anyone can send one.
    pub of_nobody: Option<Attempted>,
    /// When the app last came for the tokens of a sign-in and got them: it had an address that is its
    /// own, had shown its secret if it has one, and kept to PKCE. Through which organization somebody
    /// came for it is not looked at and not told. None when that was too long ago to be
    /// known, before the app was last set in another way or before it failed with somebody's code, and for
    /// an app of another organization.
    pub works: Option<Works>,
    /// When an app last came for the tokens of a sign-in of this person to it and got them, however it
    /// was set then: they were in. None when that was too long ago to be known.
    pub got_in: Option<OffsetDateTime>,
    /// What the organization asks of people who sign in, now. None without a person.
    pub rules: Option<Rules>,
    /// What keeps the person out of an app of the organization's own that uses SAML, though the decision lets
    /// them in. It is asked of what a sign-in asks, and nothing is written down. None where that is not
    /// looked at, too.
    pub stops: Option<SamlStop>,
    /// The groups that such an app is told of. Whether that is too much is measured where it can be signed.
    pub groups: BTreeSet<String>,
    /// When somebody was last sent with an answer to an app of the organization's own that uses SAML, as it is
    /// set now. Whether the app took it is not known here. Nobody would be sent with a request that is wrong.
    pub answered: Option<Works>,
}

/// That an app gets people in as it is set now, as its owner is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Works {
    /// When it last did with one of the owner's own people.
    At(OffsetDateTime),
    /// Only with people who came through other organizations. There can be one person in one of those, and
    /// whoever asks again and again would learn from any time, or any day, when that person was there.
    ForOthers,
}

/// Something that was tried and is in the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempted {
    pub at: OffsetDateTime,
    pub reference: Option<String>,
    /// One that [`Cause::of`] knows.
    pub event: Event,
    /// When the app was given a code for the same sign-in, and what the person had proven.
    pub opened: Option<(OffsetDateTime, Vec<Proven>)>,
    pub fetched: Fetched,
    /// Whether the app came to userinfo with a token of it, however that was answered. None when that is not
    /// known.
    pub asked_userinfo: Option<bool>,
    /// What had ended the sign-in, and when, for an app that came once it was over. None when the log
    /// does not say.
    pub ended: Option<(OffsetDateTime, EndedBy)>,
}

/// What ended a sign-in to an app, as far as an organization's log has it. That somebody signed out of
/// Hallkeep is theirs alone and in none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndedBy {
    /// The app used a refresh token a second time.
    TokenTwice,
    /// The app sent a code in a way that ends what comes of it ([`RequestFault::ends_the_sign_in`]).
    Code(RequestFault),
    /// The person signed out in the app, or the app gave up what it had.
    SignedOut,
    AppOff,
    MembershipEnded,
    /// Access was taken from the person. It is what ended the sign-in unless something else let them in.
    AccessTaken,
}

impl EndedBy {
    /// Whether the log has it because the sign-in ended with it. The others are about the person or the
    /// app, and name no sign-in.
    pub fn is_of_the_sign_in(self) -> bool {
        match self {
            Self::TokenTwice | Self::Code(_) | Self::SignedOut => true,
            Self::AppOff | Self::MembershipEnded | Self::AccessTaken => false,
        }
    }

    /// None for what ends no sign-in, and for what leaves open whether it ended one of this person's, such
    /// as the end of a group.
    pub fn of(event: &Event) -> Option<Self> {
        match event {
            Event::RefreshReplayed { .. } => Some(Self::TokenTwice),
            Event::AppRequestRefused { why, .. } if why.ends_the_sign_in() => {
                Some(Self::Code(*why))
            }
            Event::AppSignedOut { .. } => Some(Self::SignedOut),
            Event::AppChanged { changes, .. } => {
                let is_off = |one: &Change| one.field == "enabled" && one.to == "false";
                changes.iter().any(is_off).then_some(Self::AppOff)
            }
            Event::MembershipEnded { .. } => Some(Self::MembershipEnded),
            Event::AccessTaken {
                from: Holder::Person(_),
                ..
            } => Some(Self::AccessTaken),
            _ => None,
        }
    }
}

/// Whether an app exchanged its code. It is read from the sign-in that hangs on the code, so nothing
/// more is written down for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetched {
    Yes,
    /// There is time left to.
    NotYet,
    /// The time for it is over.
    Never,
    /// It was so long ago that the sign-in is gone, or there never was a code.
    NotKnown,
}

/// The app of a sign-in, as far as the organization that asks may see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFound {
    pub name: Mention<AppId>,
    pub state: AppState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppState {
    /// It belongs to the organization, which sees all that is set.
    Own(Box<App>),
    /// It belongs to another one and is open to this.
    OfAnother,
    /// It belonged to the organization, which removed it.
    /// Another one can have its name by now, which is mostly the same app, added again.
    Removed(Option<Mention<AppId>>),
    /// It is not here any more. Whether it was removed or is only closed to this organization is not
    /// known.
    Gone,
}

/// Where an app came with its request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskedAt {
    SignIn,
    Token,
    /// The same place, for new tokens in the place of old ones.
    Refresh,
    Revocation,
    Introspection,
    SignOut,
}

/// The way to an app, in the order it is gone. Reasons are found in this order as well: a test holds
/// it to the decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInStep {
    /// The app sends the person, and says what it wants.
    Request,
    /// They sign in.
    SignedIn,
    /// The app is turned on.
    App,
    /// They belong to an organization that the app is open to.
    Membership,
    /// They were given access to it.
    Access,
    /// How and when they signed in is enough for the organization and for the app.
    Rules,
    /// The app is sent a code.
    Answered,
    /// The app exchanges the code for its tokens.
    Fetched,
    /// The app exchanges a refresh token for new ones, or does something else with a token.
    Renewed,
    /// The app sends them to sign out.
    SignedOut,
}

impl SignInStep {
    pub const ALL: [Self; 10] = [
        Self::Request,
        Self::SignedIn,
        Self::App,
        Self::Membership,
        Self::Access,
        Self::Rules,
        Self::Answered,
        Self::Fetched,
        Self::Renewed,
        Self::SignedOut,
    ];

    /// Whether everyone who opens an app comes by it. Of the others there is something to say only
    /// when it went wrong there.
    pub fn is_on_the_way_in(self) -> bool {
        self <= Self::Fetched
    }
}

/// What came of a sign-in, with a name that programs can hold on to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The decision said no.
    Refused(Reason),
    /// The app sent something wrong. Where is not known of what was written down before that was.
    Request(RequestFault, Option<AskedAt>),
    /// A refresh token came a second time.
    Replayed,
    /// Nothing went wrong here, as far as this knows.
    Opened,
    /// The app was sent a code and did not come for its tokens.
    NotFetched,
    /// An app with SAML knows somebody else by what they would be called there.
    NameOfSomeoneElse,
    /// An app with SAML knows people by their address, and may not be told theirs.
    AddressNeeded,
    /// An app with SAML would be told more of them than an app takes.
    ToldTooMuch,
}

impl From<&SamlStop> for Cause {
    fn from(stop: &SamlStop) -> Self {
        match stop {
            SamlStop::AddressNeeded => Self::AddressNeeded,
            SamlStop::NameOfSomeoneElse { .. } => Self::NameOfSomeoneElse,
            SamlStop::ToldTooMuch => Self::ToldTooMuch,
        }
    }
}

/// Whether an app was opened by SAML. One that uses OpenID Connect always asks for a scope, and then comes for
/// its tokens.
pub fn is_by_saml(event: &Event) -> bool {
    matches!(event, Event::AppOpened { scopes, .. } if scopes.is_empty())
}

impl Cause {
    /// None for what is no sign-in to an app.
    pub fn of(event: &Event, fetched: Fetched) -> Option<Self> {
        match event {
            Event::AppRefused { reason, .. } => Some(Self::Refused(reason.clone())),
            Event::AppRequestRefused { why, asked_at, .. } => Some(Self::Request(*why, *asked_at)),
            Event::RefreshReplayed { .. } => Some(Self::Replayed),
            Event::AppOpened { .. } if fetched == Fetched::Never => Some(Self::NotFetched),
            Event::AppOpened { .. } => Some(Self::Opened),
            Event::SamlNameRefused { .. } => Some(Self::NameOfSomeoneElse),
            Event::SamlAnswerTooLong { .. } => Some(Self::ToldTooMuch),
            _ => None,
        }
    }

    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(reason) => reason.code(),
            Self::Request(why, _) => why.code(),
            Self::Replayed => "refresh_replayed",
            Self::Opened => "opened",
            Self::NotFetched => "code_not_fetched",
            Self::NameOfSomeoneElse => "name_of_someone_else",
            Self::AddressNeeded => "address_needed",
            Self::ToldTooMuch => "told_too_much",
        }
    }

    /// Where it stopped.
    pub fn step(&self) -> Option<SignInStep> {
        match self {
            Self::Refused(reason) => Some(reason.step()),
            Self::Request(why, asked_at) => Some(why.step(*asked_at)),
            Self::Replayed => Some(SignInStep::Renewed),
            Self::NotFetched => Some(SignInStep::Fetched),
            Self::NameOfSomeoneElse | Self::AddressNeeded | Self::ToldTooMuch => {
                Some(SignInStep::Answered)
            }
            Self::Opened => None,
        }
    }
}

impl Reason {
    /// Where on the way it is found.
    pub fn step(&self) -> SignInStep {
        match self {
            Self::Disabled => SignInStep::SignedIn,
            Self::AppOff => SignInStep::App,
            // Whoever came through an outside login is told this in place of whether they belong
            // anywhere.
            Self::NotAMember | Self::Ended | Self::ProofMissing(Missing::AnotherWay) => {
                SignInStep::Membership
            }
            Self::NoAccess => SignInStep::Access,
            // Someone who is not signed in at all is asked to, and that is no refusal. What is one is
            // a sign-in that is too old for the organization.
            Self::ProofMissing(Missing::SignIn | Missing::Method(_) | Missing::SecondStep) => {
                SignInStep::Rules
            }
        }
    }
}

impl RequestFault {
    /// Every one there is. A test finds one that is left out.
    pub const ALL: [Self; 27] = [
        Self::AppUnknown,
        Self::AppNotProven,
        Self::RedirectAddress,
        Self::Unreadable,
        Self::NotSupported,
        Self::Scope,
        Self::PkceMissing,
        Self::PkceMethod,
        Self::SomeoneElse,
        Self::WayOfSignIn,
        Self::CodeUnknown,
        Self::CodeOfAnotherApp,
        Self::CodeExpired,
        Self::CodeUsed,
        Self::CodeOver,
        Self::CodeRedirectAddress,
        Self::VerifierWrong,
        Self::VerifierNotExpected,
        Self::RefreshNotAllowed,
        Self::RefreshUnknown,
        Self::RefreshOfAnotherApp,
        Self::RefreshExpired,
        Self::RefreshOver,
        Self::RefreshScope,
        Self::TokenOfAnotherApp,
        Self::SignOutAddress,
        Self::SignOutHint,
    ];

    /// A name for programs, which never changes. It is the one that the log has.
    pub fn code(self) -> &'static str {
        match self {
            Self::AppUnknown => "app_unknown",
            Self::AppNotProven => "app_not_proven",
            Self::RedirectAddress => "redirect_address",
            Self::Unreadable => "unreadable",
            Self::NotSupported => "not_supported",
            Self::Scope => "scope",
            Self::PkceMissing => "pkce_missing",
            Self::PkceMethod => "pkce_method",
            Self::SomeoneElse => "someone_else",
            Self::WayOfSignIn => "way_of_sign_in",
            Self::CodeUnknown => "code_unknown",
            Self::CodeOfAnotherApp => "code_of_another_app",
            Self::CodeExpired => "code_expired",
            Self::CodeUsed => "code_used",
            Self::CodeOver => "code_over",
            Self::CodeRedirectAddress => "code_redirect_address",
            Self::VerifierWrong => "verifier_wrong",
            Self::VerifierNotExpected => "verifier_not_expected",
            Self::RefreshNotAllowed => "refresh_not_allowed",
            Self::RefreshUnknown => "refresh_unknown",
            Self::RefreshOfAnotherApp => "refresh_of_another_app",
            Self::RefreshExpired => "refresh_expired",
            Self::RefreshOver => "refresh_over",
            Self::RefreshScope => "refresh_scope",
            Self::TokenOfAnotherApp => "token_of_another_app",
            Self::SignOutAddress => "sign_out_address",
            Self::SignOutHint => "sign_out_hint",
        }
    }

    /// Whether what came of the code is over with it, because somebody else may have the code.
    pub fn ends_the_sign_in(self) -> bool {
        match self {
            Self::CodeUsed
            | Self::CodeRedirectAddress
            | Self::VerifierWrong
            | Self::VerifierNotExpected => true,
            Self::AppUnknown
            | Self::AppNotProven
            | Self::RedirectAddress
            | Self::Unreadable
            | Self::NotSupported
            | Self::Scope
            | Self::PkceMissing
            | Self::PkceMethod
            | Self::SomeoneElse
            | Self::WayOfSignIn
            | Self::CodeUnknown
            | Self::CodeOfAnotherApp
            | Self::CodeExpired
            | Self::CodeOver
            | Self::RefreshNotAllowed
            | Self::RefreshUnknown
            | Self::RefreshOfAnotherApp
            | Self::RefreshExpired
            | Self::RefreshOver
            | Self::RefreshScope
            | Self::TokenOfAnotherApp
            | Self::SignOutAddress
            | Self::SignOutHint => false,
        }
    }

    /// What it says against the app when it came with the code of a sign-in to it, which no stranger has.
    pub fn against_the_app(self) -> AgainstTheApp {
        match self {
            Self::AppNotProven
            | Self::CodeRedirectAddress
            | Self::VerifierWrong
            | Self::VerifierNotExpected => AgainstTheApp::AtOnce,
            Self::CodeUsed | Self::CodeExpired => AgainstTheApp::InARow,
            // The person signed out meanwhile, or the code was another app's.
            Self::CodeOver | Self::CodeOfAnotherApp
            // These come with no code of theirs.
            | Self::CodeUnknown
            | Self::AppUnknown
            | Self::RedirectAddress
            | Self::Unreadable
            | Self::NotSupported
            | Self::Scope
            | Self::PkceMissing
            | Self::PkceMethod
            | Self::SomeoneElse
            | Self::WayOfSignIn
            | Self::RefreshNotAllowed
            | Self::RefreshUnknown
            | Self::RefreshOfAnotherApp
            | Self::RefreshExpired
            | Self::RefreshOver
            | Self::RefreshScope
            | Self::TokenOfAnotherApp
            | Self::SignOutAddress
            | Self::SignOutHint => AgainstTheApp::Nothing,
        }
    }

    /// Where on the way it is found. The same fault can be in several requests.
    pub fn step(self, asked_at: Option<AskedAt>) -> SignInStep {
        match self {
            Self::RedirectAddress | Self::Scope | Self::PkceMissing | Self::PkceMethod => {
                SignInStep::Request
            }
            Self::SomeoneElse | Self::WayOfSignIn => SignInStep::Rules,
            Self::CodeUnknown
            | Self::CodeOfAnotherApp
            | Self::CodeExpired
            | Self::CodeUsed
            | Self::CodeOver
            | Self::CodeRedirectAddress
            | Self::VerifierWrong
            | Self::VerifierNotExpected => SignInStep::Fetched,
            Self::RefreshNotAllowed
            | Self::RefreshUnknown
            | Self::RefreshOfAnotherApp
            | Self::RefreshExpired
            | Self::RefreshOver
            | Self::RefreshScope
            | Self::TokenOfAnotherApp => SignInStep::Renewed,
            Self::SignOutAddress | Self::SignOutHint => SignInStep::SignedOut,
            Self::AppNotProven | Self::AppUnknown | Self::Unreadable | Self::NotSupported => {
                match asked_at {
                    None if self == Self::AppNotProven => SignInStep::Fetched,
                    None | Some(AskedAt::SignIn) => SignInStep::Request,
                    Some(AskedAt::Token) => SignInStep::Fetched,
                    Some(AskedAt::Refresh | AskedAt::Revocation | AskedAt::Introspection) => {
                        SignInStep::Renewed
                    }
                    Some(AskedAt::SignOut) => SignInStep::SignedOut,
                }
            }
        }
    }
}

/// What stands in a stored address where something was cut out of it.
pub const LEFT_OUT: &str = "...";
/// What stands at the end of what had something in it that cannot be seen, which was taken out.
pub const UNSEEN: &str = " (with something that cannot be seen)";
/// What stands at the end of what was too long to be stored.
pub const CUT: &str = " (cut)";

/// Whether a stored address is the very one that was sent. Of any other it cannot be said that it is the
/// same as another, only that it is like it.
pub fn is_as_sent(stored: &str) -> bool {
    !stored.contains(LEFT_OUT) && !stored.contains(UNSEEN) && !stored.ends_with(CUT)
}

/// Whether what was sent can have been this address, by what is stored of it: something stands wherever
/// something was left out.
pub fn could_be(stored: &str, address: &str) -> bool {
    if stored.contains(UNSEEN) {
        return false;
    }
    let (stored, is_cut) = match stored.strip_suffix(CUT) {
        Some(stored) => (stored, true),
        None => (stored, false),
    };
    let mut parts = stored.split(LEFT_OUT);
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = address.strip_prefix(first) else {
        return false;
    };
    let mut last = None;
    for part in parts {
        // The one before was found where it comes first, which leaves the most for those after it.
        if let Some(before) = last.replace(part) {
            let Some((_, after)) = rest.split_once(before) else {
                return false;
            };
            rest = after;
        }
    }
    match last {
        None => is_cut || rest.is_empty(),
        Some(last) if is_cut => rest.contains(last),
        Some(last) => rest.ends_with(last),
    }
}

/// An address that an app sent beside the nearest of those that it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compared {
    pub sent: String,
    pub registered: String,
    /// In the order they are in an address. There is at least one.
    pub differences: Vec<Difference>,
}

/// One thing in which two addresses differ, with that part of each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub what: Differs,
    pub sent: String,
    pub registered: String,
}

impl Difference {
    /// In a sentence.
    pub fn detail(&self) -> String {
        let (sent, registered) = (&self.sent, &self.registered);
        let or_none = |part: &str, what: &str| {
            if part.is_empty() {
                format!("no {what}")
            } else {
                format!("the {what} {}", part.trim_start_matches([':', '?']))
            }
        };
        let both = |what: &str| {
            format!(
                "What was sent has {}, and the registered address has {}.",
                or_none(sent, what),
                or_none(registered, what)
            )
        };
        match self.what {
            Differs::EncodedTwice => {
                "What was sent was encoded twice: the app encodes it, and then its library does so again.".to_owned()
            }
            Differs::Incomplete => {
                format!("What was sent is no whole address. It has to begin as the registered one does: {registered}")
            }
            Differs::Scheme => format!(
                "What was sent begins with {sent}, and the registered address with {registered}. An app behind a proxy often does not know that it is reached by https."
            ),
            Differs::BeforeHost => "Something stands before the host in what was sent, up to an @.".to_owned(),
            Differs::Host => both("host"),
            Differs::Port => both("port"),
            Differs::Path => both("path"),
            Differs::SlashAtEnd if sent.strip_suffix('/') == Some(registered) => {
                "What was sent has a slash at the end, and the registered address has none.".to_owned()
            }
            Differs::SlashAtEnd => {
                "What was sent has no slash at the end, and the registered address has one.".to_owned()
            }
            Differs::UpperCase => format!(
                "Capital and small letters differ: {sent} was sent, and {registered} is registered."
            ),
            Differs::Encoded => format!(
                "The same letters are written in another way: {sent} was sent, and {registered} is registered."
            ),
            Differs::Query => both("query"),
            Differs::Fragment => {
                "What was sent has something after a #, which no address to return to may have.".to_owned()
            }
            Differs::Hidden => {
                "What was sent has something in it that cannot be seen, such as a space at the end.".to_owned()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Differs {
    /// Written for an address inside another one a second time: `https%3A%2F%2F`.
    EncodedTwice,
    /// It does not begin as an address does.
    Incomplete,
    /// `http` for `https`, or the other way round.
    Scheme,
    /// Something with an `@` stands before the host.
    BeforeHost,
    Host,
    Port,
    Path,
    /// Only a slash at the end of the path.
    SlashAtEnd,
    /// Only capital and small letters.
    UpperCase,
    /// The same letters, some of them written as `%` and a number.
    Encoded,
    Query,
    /// Something after a `#`.
    Fragment,
    /// Nothing that shows: a space at the end, or a character that cannot be seen.
    Hidden,
}

impl Differs {
    /// How far two addresses are from each other that differ in this.
    fn weight(self) -> u32 {
        match self {
            Self::Host | Self::Incomplete => 32,
            Self::Path => 12,
            Self::Query | Self::BeforeHost => 6,
            Self::Port => 5,
            Self::Scheme => 3,
            Self::EncodedTwice
            | Self::SlashAtEnd
            | Self::UpperCase
            | Self::Encoded
            | Self::Fragment
            | Self::Hidden => 1,
        }
    }
}

/// Holds an address that was refused against those that would have been right, and says in what it
/// differs from the nearest. This is for telling only: whether an address is allowed is
/// [`may_return_to`]. `public` is whether the app has no secret, as there.
///
/// [`may_return_to`]: crate::may_return_to
pub fn compare(sent: &str, registered: &[String], public: bool) -> Option<Compared> {
    if sent.is_empty() {
        return None;
    }
    let compared = registered.iter().map(|registered| {
        let differences = differences(sent, registered, public);
        let far: u32 = differences.iter().map(|one| one.what.weight()).sum();
        (far, registered, differences)
    });
    let (_, registered, differences) = compared.min_by_key(|(far, ..)| *far)?;
    Some(Compared {
        sent: sent.to_owned(),
        registered: registered.clone(),
        differences,
    })
}

impl Compared {
    /// Whether the address leads to a place that the app has another address at, over the same kind of
    /// connection, and is written as an address is. Any other is not one to add. Neither is one of which
    /// something was left out, nor one that a browser takes for another: with a step up in its path it
    /// leads to a page of the app that nobody meant.
    pub fn is_at_the_same_place(&self) -> bool {
        is_as_sent(&self.sent)
            && !steps_elsewhere(&self.sent)
            && self.differences.iter().all(|one| match one.what {
                Differs::Path | Differs::SlashAtEnd | Differs::Query => true,
                Differs::UpperCase => one.sent.starts_with('/'),
                Differs::EncodedTwice
                | Differs::Incomplete
                | Differs::Scheme
                | Differs::BeforeHost
                | Differs::Host
                | Differs::Port
                | Differs::Encoded
                | Differs::Fragment
                | Differs::Hidden => false,
            })
    }
}

/// Whether a part of the path is `.` or `..`, or has a slash in it, however often it was encoded.
fn steps_elsewhere(address: &str) -> bool {
    let path = Parts::of(address).map_or("", |parts| parts.path);
    path.split('/').any(|part| {
        let part = fully_decoded(part);
        part == "." || part == ".." || part.contains(['/', '\\'])
    })
}

/// An address in the parts that people know. It is never put together again to go anywhere.
struct Parts<'a> {
    scheme: &'a str,
    before_host: &'a str,
    host: &'a str,
    port: &'a str,
    path: &'a str,
    query: &'a str,
    fragment: &'a str,
}

impl<'a> Parts<'a> {
    fn of(address: &'a str) -> Option<Self> {
        let (scheme, rest) = address.split_once(':')?;
        let is_scheme = |scheme: &str| {
            let mut letters = scheme.chars();
            letters.next().is_some_and(|one| one.is_ascii_alphabetic())
                && letters.all(|one| one.is_ascii_alphanumeric() || "+-.".contains(one))
        };
        if !is_scheme(scheme) {
            return None;
        }
        let at = |text: &'a str, mark: char| text.find(mark).unwrap_or(text.len());
        let (rest, fragment) = rest.split_at(at(rest, '#'));
        let (rest, query) = rest.split_at(at(rest, '?'));
        // An app on a phone can have `com.example.app:/callback`.
        let (place, path) = match rest.strip_prefix("//") {
            Some(rest) => rest.split_at(at(rest, '/')),
            None => ("", rest),
        };
        let (before_host, place) = match place.rfind('@') {
            Some(sign) => place.split_at(sign + 1),
            None => ("", place),
        };
        // The colons of an address like `[::1]` are not before a port.
        let after_bracket = place.rfind(']').unwrap_or(0);
        let (_, after) = place.split_at(after_bracket);
        let port = after.find(':').map(|at| after_bracket + at);
        let (host, port) = place.split_at(port.unwrap_or(place.len()));
        Some(Self {
            scheme,
            before_host,
            host,
            port,
            path,
            query,
            fragment,
        })
    }
}

/// How often something can have been encoded that is still read here. Nobody does it more often by
/// mistake.
const ENCODED: usize = 3;

/// An address that was encoded as a whole, once more than it should be or several times, as it was before,
/// with how often. None for one that begins as an address does, and for what is none.
pub fn encoded_again(sent: &str) -> Option<(String, usize)> {
    if sent.contains("://") {
        return None;
    }
    let mut text = sent.to_owned();
    for times in 1..=ENCODED {
        text = decoded(&text);
        if text.contains("://") {
            return Some((text, times));
        }
    }
    None
}

/// Without any `%` and number that stands for a letter, however often that was done.
pub fn fully_decoded(text: &str) -> String {
    (0..ENCODED).fold(text.to_owned(), |text, _| decoded(&text))
}

/// With each `%` and number as the letter that it stands for.
fn decoded(text: &str) -> String {
    let mut parts = text.split('%');
    let mut read = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let letter = part.split_at_checked(2).and_then(|(number, rest)| {
            let is_number = number.bytes().all(|one| one.is_ascii_hexdigit());
            let letter = u8::from_str_radix(number, 16).ok()?;
            is_number.then_some((letter, rest))
        });
        let (letter, rest) = letter.unwrap_or((b'%', part));
        read.push(letter);
        read.extend_from_slice(rest.as_bytes());
    }
    String::from_utf8_lossy(&read).into_owned()
}

fn differences(sent: &str, registered: &str, public: bool) -> Vec<Difference> {
    let differ = |what, sent: &str, registered: &str| Difference {
        what,
        sent: sent.to_owned(),
        registered: registered.to_owned(),
    };
    let is_unseen = sent.contains(UNSEEN);
    let sent = &sent.replace(UNSEEN, "");
    let mut found = Vec::new();
    let before = encoded_again(sent).map(|(before, _)| before);
    if let Some(before) = &before {
        found.push(differ(Differs::EncodedTwice, sent, before));
    }
    let sent = before.as_deref().unwrap_or(sent);
    let (Some(ours), Some(theirs)) = (Parts::of(sent), Parts::of(registered)) else {
        found.push(differ(Differs::Incomplete, sent, registered));
        return found;
    };
    // Whatever port was free on the person's own machine is right.
    let is_any_port = public && without_port(sent).is_some() && without_port(registered).is_some();
    let mut hold = |what, sent: &str, registered: &str| {
        if sent == registered {
            return;
        }
        let what = if sent.eq_ignore_ascii_case(registered) {
            Differs::UpperCase
        } else if what == Differs::Path && is_only_a_slash(sent, registered) {
            Differs::SlashAtEnd
        } else if what == Differs::Path && decoded(sent) == decoded(registered) {
            Differs::Encoded
        } else {
            what
        };
        found.push(differ(what, sent, registered));
    };
    hold(Differs::Scheme, ours.scheme, theirs.scheme);
    hold(Differs::BeforeHost, ours.before_host, theirs.before_host);
    hold(Differs::Host, ours.host, theirs.host);
    if !is_any_port {
        hold(Differs::Port, ours.port, theirs.port);
    }
    hold(Differs::Path, ours.path, theirs.path);
    hold(Differs::Query, ours.query, theirs.query);
    hold(Differs::Fragment, ours.fragment, theirs.fragment);
    if is_unseen || found.is_empty() {
        found.push(differ(Differs::Hidden, sent, registered));
    }
    found
}

fn is_only_a_slash(one: &str, other: &str) -> bool {
    one.strip_suffix('/') == Some(other) || other.strip_suffix('/') == Some(one)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// The names come from what the log stores, so none can be left out of the list.
    #[test]
    fn every_fault_has_its_place_and_the_name_it_is_stored_by() {
        let error = serde_json::from_str::<RequestFault>("\"nothing\"").unwrap_err();
        let error = error.to_string();
        let stored: BTreeSet<&str> = error.split('`').skip(3).step_by(2).collect();
        let listed: BTreeSet<&str> = RequestFault::ALL.map(RequestFault::code).into();
        assert_eq!(listed, stored);
        for fault in RequestFault::ALL {
            let stored = serde_json::to_value(fault).unwrap();
            assert_eq!(stored, fault.code());
        }
    }

    /// Someone who has the name reads the explanation of that, and of nothing else.
    #[test]
    fn no_two_causes_have_the_same_name() {
        let reasons = [
            Reason::Disabled,
            Reason::AppOff,
            Reason::NotAMember,
            Reason::Ended,
            Reason::NoAccess,
            Missing::SignIn.into(),
            Missing::AnotherWay.into(),
            Missing::Method(BTreeSet::new()).into(),
            Missing::SecondStep.into(),
        ];
        let count = reasons.len() + RequestFault::ALL.len() + 3;
        let reasons = reasons.into_iter().map(Cause::Refused);
        let faults = RequestFault::ALL.map(|why| Cause::Request(why, None));
        let rest = [Cause::Replayed, Cause::Opened, Cause::NotFetched];
        let names: BTreeSet<_> = reasons
            .chain(faults)
            .chain(rest)
            .map(|cause| cause.code())
            .collect();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn the_steps_are_in_their_order() {
        assert!(SignInStep::ALL.is_sorted());
        let on_the_way = SignInStep::ALL
            .iter()
            .filter(|step| step.is_on_the_way_in());
        assert_eq!(on_the_way.count(), 8);
    }

    #[test]
    fn the_same_fault_is_where_the_app_made_it() {
        for (asked_at, step) in [
            (None, SignInStep::Request),
            (Some(AskedAt::SignIn), SignInStep::Request),
            (Some(AskedAt::Token), SignInStep::Fetched),
            (Some(AskedAt::Refresh), SignInStep::Renewed),
            (Some(AskedAt::Revocation), SignInStep::Renewed),
            (Some(AskedAt::SignOut), SignInStep::SignedOut),
        ] {
            assert_eq!(RequestFault::Unreadable.step(asked_at), step);
        }
        // Only the token endpoint said this before it was written down where.
        assert_eq!(RequestFault::AppNotProven.step(None), SignInStep::Fetched);
    }

    const REGISTERED: &str = "https://wiki.example.com/callback";

    fn found(sent: &str, registered: &[&str]) -> Compared {
        let registered: Vec<_> = registered.iter().map(|one| (*one).to_owned()).collect();
        compare(sent, &registered, false).unwrap()
    }

    #[test]
    fn an_address_is_told_apart_from_the_registered_one_by_what_differs() {
        use Differs::*;
        for (sent, what, ours, theirs) in [
            (
                "https://wiki.example.com/callback/",
                SlashAtEnd,
                "/callback/",
                "/callback",
            ),
            ("http://wiki.example.com/callback", Scheme, "http", "https"),
            ("https://wiki.example.com:8443/callback", Port, ":8443", ""),
            (
                "https://wiki.example.com/Callback",
                UpperCase,
                "/Callback",
                "/callback",
            ),
            (
                "https://Wiki.example.com/callback",
                UpperCase,
                "Wiki.example.com",
                "wiki.example.com",
            ),
            (
                "https://wiki.example.com/%63allback",
                Encoded,
                "/%63allback",
                "/callback",
            ),
            (
                "https://wiki.example.com/oauth",
                Path,
                "/oauth",
                "/callback",
            ),
            (
                "https://wiki.example.com/callback?a=...",
                Query,
                "?a=...",
                "",
            ),
            (
                "https://wiki.example.com/callback#...",
                Fragment,
                "#...",
                "",
            ),
            (
                "https://docs.example.com/callback",
                Host,
                "docs.example.com",
                "wiki.example.com",
            ),
            (
                "https://...@wiki.example.com/callback",
                BeforeHost,
                "...@",
                "",
            ),
            ("/callback", Incomplete, "/callback", REGISTERED),
            ("1https://a", Incomplete, "1https://a", REGISTERED),
            (REGISTERED, Hidden, REGISTERED, REGISTERED),
        ] {
            let compared = found(sent, &[REGISTERED]);
            let expected = Difference {
                what,
                sent: ours.to_owned(),
                registered: theirs.to_owned(),
            };
            assert_eq!(compared.differences, [expected], "{sent}");
        }
        let twice = found(
            "https%3A%2F%2Fwiki.example.com%2Fcallback%2F",
            &[REGISTERED],
        );
        let what: Vec<_> = twice.differences.iter().map(|one| one.what).collect();
        assert_eq!(what, [EncodedTwice, SlashAtEnd]);
        assert_eq!(compare("", &[REGISTERED.to_owned()], false), None);
        assert_eq!(compare(REGISTERED, &[], false), None);
        let thrice = found("https%25253A%25252F%25252Fwiki.example.com", &[REGISTERED]);
        assert_eq!(thrice.differences[0].what, EncodedTwice);
        let unseen = found(&format!("{REGISTERED}/{UNSEEN}"), &[REGISTERED]);
        let what: Vec<_> = unseen.differences.iter().map(|one| one.what).collect();
        assert_eq!(what, [SlashAtEnd, Hidden]);
        let phone = found("com.example.app:/Back", &["com.example.app:/back"]);
        assert_eq!(phone.differences[0].what, UpperCase);
        let v6 = found("http://[::1]:80/a", &["http://[::1]/a"]);
        assert_eq!((v6.differences[0].what, v6.differences.len()), (Port, 1));
    }

    #[test]
    fn a_letter_is_read_from_its_number() {
        for (text, read) in [
            ("a%2Fb%2f", "a/b/"),
            ("%C3%A9%41", "\u{e9}A"),
            ("%%41%4", "%A%4"),
            ("100% %+f %zz %", "100% %+f %zz %"),
            ("%\u{e9}", "%\u{e9}"),
            ("", ""),
        ] {
            assert_eq!(decoded(text), read);
        }
    }

    /// Whoever reads it knows what to look for: each says what was sent and what is registered.
    #[test]
    fn a_difference_is_told_in_a_sentence() {
        let told = |sent: &str, registered: &str| {
            let compared = found(sent, &[registered]);
            compared.differences[0].detail()
        };
        let with_slash = format!("{REGISTERED}/");
        for (sent, registered, detail) in [
            (
                with_slash.as_str(),
                REGISTERED,
                "What was sent has a slash at the end, and the registered address has none.",
            ),
            (
                REGISTERED,
                &with_slash,
                "What was sent has no slash at the end, and the registered address has one.",
            ),
            (
                "https://wiki.example.com:8443/callback",
                REGISTERED,
                "What was sent has the port 8443, and the registered address has no port.",
            ),
            (
                "https://wiki.example.com/Callback",
                REGISTERED,
                "Capital and small letters differ: /Callback was sent, and /callback is registered.",
            ),
        ] {
            assert_eq!(told(sent, registered), detail);
        }
    }

    /// Both are read from the log, and each kind of entry says one thing.
    #[test]
    fn an_entry_says_where_it_stopped_and_what_ended_a_sign_in() {
        use RequestFault::*;
        let app = || Mention {
            id: AppId::new(),
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let robin = || Named {
            id: MembershipId::new(),
            name: "Robin Vega".to_owned(),
        };
        let fault = |why| Event::AppRequestRefused {
            app: Some(app()),
            why,
            sign_in: None,
            sent: None,
            allowed: Vec::new(),
            asked_at: Some(AskedAt::Token),
            told_app: None,
            saml: None,
        };
        let changed = |field: &str, to: &str| Event::AppChanged {
            app: app(),
            changes: vec![Change {
                field: field.to_owned(),
                from: String::new(),
                to: to.to_owned(),
            }],
        };
        let taken = |from| Event::AccessTaken {
            app: app(),
            from,
            role: None,
            by_app: None,
        };
        let opened = Event::AppOpened {
            app: app(),
            scopes: Vec::new(),
            email: None,
            sign_in: None,
            with: Vec::new(),
            not_kept: Vec::new(),
            login: None,
        };
        let refused = Event::AppRefused {
            app: app(),
            reason: Reason::NoAccess,
            sign_in: None,
        };
        let replayed = Event::RefreshReplayed {
            app: app(),
            sign_in: None,
        };
        let signed_out = Event::AppSignedOut {
            app: app(),
            sign_in: None,
        };
        let left = Event::MembershipEnded {
            member: robin(),
            roles: BTreeSet::new(),
            on_date: None,
        };
        let (group, person) = (
            Holder::Group(Mention {
                id: crate::GroupId::new(),
                name: "staff".to_owned(),
                title: "Staff".to_owned(),
            }),
            Holder::Person(robin()),
        );
        let request = |why| {
            Some((
                Cause::Request(why, Some(AskedAt::Token)),
                Some(SignInStep::Fetched),
            ))
        };
        let because = |cause, step| Some((cause, Some(step)));
        for (event, fetched, cause, ended) in [
            (
                refused,
                Fetched::Yes,
                because(Cause::Refused(Reason::NoAccess), SignInStep::Access),
                None,
            ),
            (
                replayed,
                Fetched::Yes,
                because(Cause::Replayed, SignInStep::Renewed),
                Some((EndedBy::TokenTwice, true)),
            ),
            (
                opened.clone(),
                Fetched::Never,
                because(Cause::NotFetched, SignInStep::Fetched),
                None,
            ),
            (
                opened.clone(),
                Fetched::Yes,
                Some((Cause::Opened, None)),
                None,
            ),
            (opened, Fetched::NotYet, Some((Cause::Opened, None)), None),
            (fault(CodeOver), Fetched::Yes, request(CodeOver), None),
            (
                fault(CodeUsed),
                Fetched::Yes,
                request(CodeUsed),
                Some((EndedBy::Code(CodeUsed), true)),
            ),
            (
                signed_out,
                Fetched::Yes,
                None,
                Some((EndedBy::SignedOut, true)),
            ),
            (
                changed("enabled", "false"),
                Fetched::Yes,
                None,
                Some((EndedBy::AppOff, false)),
            ),
            (changed("enabled", "true"), Fetched::Yes, None, None),
            (changed("title", "false"), Fetched::Yes, None, None),
            (
                left,
                Fetched::Yes,
                None,
                Some((EndedBy::MembershipEnded, false)),
            ),
            (
                taken(person),
                Fetched::Yes,
                None,
                Some((EndedBy::AccessTaken, false)),
            ),
            // Whether they were in the group is not known here.
            (taken(group), Fetched::Yes, None, None),
        ] {
            let found = Cause::of(&event, fetched).map(|cause| (cause.clone(), cause.step()));
            assert_eq!(found, cause, "{event:?}");
            let of = EndedBy::of(&event).map(|ended| (ended, ended.is_of_the_sign_in()));
            assert_eq!(of, ended, "{event:?}");
        }
        let ends = RequestFault::ALL.into_iter();
        let ends: Vec<_> = ends.filter(|why| why.ends_the_sign_in()).collect();
        assert_eq!(
            ends,
            [
                CodeUsed,
                CodeRedirectAddress,
                VerifierWrong,
                VerifierNotExpected
            ]
        );
    }

    /// An app on the person's own machine takes whatever port is free, which is no mistake.
    #[test]
    fn a_free_port_is_no_difference_where_it_is_not_compared() {
        let differ = |sent: &str, registered: &str, public: bool| {
            let compared = compare(sent, &[registered.to_owned()], public).unwrap();
            let all = compared.differences.iter().map(|one| one.what);
            all.collect::<Vec<_>>()
        };
        let (sent, registered) = ("http://127.0.0.1:5123/Back", "http://127.0.0.1/back");
        assert_eq!(differ(sent, registered, true), [Differs::UpperCase]);
        assert_eq!(
            differ(sent, registered, false),
            [Differs::Port, Differs::UpperCase]
        );
        let named = "http://localhost:5123/back";
        assert_eq!(
            differ(named, "http://localhost/back", true),
            [Differs::Port]
        );
    }

    /// What was changed before it was stored is like another address at most, and never the same.
    #[test]
    fn an_address_that_was_changed_can_only_be_like_another() {
        for (stored, address, could) in [
            (REGISTERED, REGISTERED, true),
            (REGISTERED, "https://wiki.example.com/callback/", false),
            (
                "https://wiki.example.com/...",
                "https://wiki.example.com/x",
                true,
            ),
            (
                "https://wiki.example.com/...",
                "https://docs.example.com/x",
                false,
            ),
            (
                "https://wiki.example.com/callback?...&b=...",
                "https://wiki.example.com/callback?a=1&b=2",
                true,
            ),
            (
                "https://wiki.example.com/callback?...&b=...#...",
                "https://wiki.example.com/callback?a=1&b=2",
                false,
            ),
            (
                "https://wiki.example.com/.../a",
                "https://wiki.example.com/x/a",
                true,
            ),
            (
                "https://wiki.example.com/.../a",
                "https://wiki.example.com/x/ab",
                false,
            ),
            ("https://wiki.example.com/call (cut)", REGISTERED, true),
            (
                "https://wiki.example.com/... (cut)",
                "https://wiki.example.com/x",
                true,
            ),
            (
                "https://wiki.example.com/.../a (cut)",
                "https://wiki.example.com/x/ab",
                true,
            ),
            ("https://docs.example.com/... (cut)", REGISTERED, false),
        ] {
            assert_eq!(could_be(stored, address), could, "{stored} {address}");
            assert_eq!(
                is_as_sent(stored),
                stored.starts_with(REGISTERED) && !stored.contains('?')
            );
        }
        let unseen = format!("{REGISTERED}{UNSEEN}");
        assert!(!could_be(&unseen, REGISTERED) && !is_as_sent(&unseen));
    }

    #[test]
    fn it_is_held_against_the_nearest() {
        let registered = [
            "https://docs.example.com/callback/",
            "https://wiki.example.com/other",
            "https://wiki.example.com/callback",
            "http://localhost:3000/callback",
        ];
        for (sent, nearest) in [
            ("https://wiki.example.com/callback/", 2),
            ("http://wiki.example.com/callback", 2),
            ("https://wiki.example.com/Other", 1),
            ("http://localhost:3001/callback", 3),
            ("https://docs.example.com/callback", 0),
        ] {
            assert_eq!(
                found(sent, &registered).registered,
                registered[nearest],
                "{sent}"
            );
        }
    }

    /// What is offered to be added goes nowhere that the app does not have people sent to already.
    #[test]
    fn only_an_address_at_the_same_place_is_one_to_add() {
        for (sent, is) in [
            ("https://wiki.example.com/callback/", true),
            ("https://wiki.example.com/Callback", true),
            ("https://wiki.example.com/other", true),
            ("https://wiki.example.com/callback?a=b", true),
            // Something was left out of these.
            ("https://wiki.example.com/callback?a=...", false),
            ("https://wiki.example.com/other (cut)", false),
            // A browser takes these for other addresses than they look.
            ("https://wiki.example.com/callback/../admin", false),
            ("https://wiki.example.com/callback/%2e%2E/admin", false),
            ("https://wiki.example.com/callback/.%252e", false),
            ("https://wiki.example.com/callback%2F..", false),
            ("https://wiki.example.com/callback%5cadmin", false),
            ("https://wiki.example.com/./callback", false),
            ("http://wiki.example.com/callback", false),
            ("https://WIKI.example.com/callback", false),
            ("https://other.example.com/callback", false),
            ("https://wiki.example.com:444/callback", false),
            ("https://...@wiki.example.com/callback", false),
            ("https%3A%2F%2Fwiki.example.com%2Fcallback%2F", false),
            ("https://wiki.example.com/callback#...", false),
            ("callback", false),
        ] {
            assert_eq!(
                found(sent, &[REGISTERED]).is_at_the_same_place(),
                is,
                "{sent}"
            );
        }
    }

    proptest! {
        /// Whatever an app sends. There is always something to point out.
        #[test]
        fn any_text_can_be_compared(sent in "[a-zé:/?#@%.\\[\\]0-9]{1,30}", other in "\\PC{1,20}") {
            let registered = [REGISTERED.to_owned(), other];
            let compared = compare(&sent, &registered, true).unwrap();
            prop_assert!(!compared.differences.is_empty());
        }
    }
}

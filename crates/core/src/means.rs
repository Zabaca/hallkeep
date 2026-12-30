//! A person's means to sign in besides passkeys, and their way back when they lost them (ticket
//! 12).

use std::collections::BTreeSet;
use std::future::Future;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{
    Acting, AppId, Attempt, CameFrom, ConnectedAccount, FullySignedIn, MeansVersion, MembershipId,
    Method, Missing, NewJob, NewPasskey, OrganizationId, PersonId, ProofRow, Proven, RequestId,
    Rules, RulesRow, SecondStep, SessionId, SessionRow, SignedInBy, Storage,
};

/// How long the state between the two steps of a sign-in is good for.
pub const FIRST_STEP_LASTS: Duration = Duration::minutes(10);
/// The same of six digits that were sent by mail.
pub const CODE_LASTS: Duration = Duration::minutes(10);
/// How many recovery links of one person can wait at once. Whoever asks for more gets no more letters
/// until one is over, and nobody has to say so: the last letter is there.
pub const MOST_LINKS: i64 = 5;
/// How long after it a person is told on their own pages that someone came back as them.
const RECOVERY_IS_SHOWN_FOR: Duration = Duration::days(7);
/// For how long a password that was just set stands for what it took to set it: a link that was theirs,
/// or a full sign-in. Whoever has a password and nothing else sets up the rest in this time.
const PASSWORD_IS_NEW_FOR: Duration = Duration::minutes(15);

/// What a person could show, as it is kept. What they did show is in their session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Has {
    pub passkeys: usize,
    /// When their password was set, if they have one.
    pub password_since: Option<OffsetDateTime>,
    /// Whether an app of theirs shows digits that were seen to be right.
    pub second_step: bool,
    /// Recovery codes that were not used yet.
    pub recovery_codes: usize,
    /// Whether an address was shown to be theirs. Without one there is no signing in with a password.
    pub address: bool,
    /// Whether a code can be sent to it: there is one, and Hallkeep has a mail server.
    pub gets_codes: bool,
    /// Whether a code could show an address to be theirs that does not count yet: they gave it, or an
    /// organization of theirs shows it, and Hallkeep has a mail server.
    pub to_show: bool,
}

impl Rules {
    /// Whether nobody opens this organization with one thing alone, such as a password. A passkey is
    /// two: the device, and the finger or PIN that it asks for.
    pub fn asks_for_two(&self) -> bool {
        let one = [Method::Password, Method::EmailCode];
        self.unread || self.second_step || !one.iter().any(|one| self.methods.contains(one))
    }

    /// Whether everybody has to come through the organization's own outside login: they take that, and nothing beside
    /// it. The login of an app at Google or GitHub is not that one, whoever makes the app can close it, and rules that
    /// take it as well do not have everybody come through their own.
    pub fn take_only_outside(&self) -> bool {
        self.methods.iter().eq([&Method::OutsideLogin])
    }

    /// Whether they take nothing but outside logins, their own or an app's, which no means of a person's opens.
    pub fn take_nothing_own(&self) -> bool {
        let outside = [Method::OutsideLogin, Method::OutsideLoginOfApp];
        !self.methods.is_empty() && self.methods.iter().all(|method| outside.contains(method))
    }
}

impl RulesRow {
    /// What this organization asks of a person's own means, with the usual in place of what nobody can meet. One that
    /// takes nothing but its outside login asks for the usual, and is never left out: by means of their own somebody
    /// connects the account that opens it.
    fn of_own(&self) -> Rules {
        if self.rules.take_nothing_own() {
            return Rules::default();
        }
        Rules {
            unread: self.rules.unread,
            ..self.rules.or_usual()
        }
    }
}

/// The rules that a person's own means are held against: see [`RulesRow::of_own`]. The usual ones, when they belong to
/// no organization.
pub(crate) fn asked_of_own(belongs_to: &[RulesRow]) -> Vec<(Option<OrganizationId>, Rules)> {
    let asked = belongs_to.iter();
    let mut asked: Vec<_> = asked
        .map(|row| (Some(row.organization), row.of_own()))
        .collect();
    if asked.is_empty() {
        asked.push((None, Rules::default()));
    }
    asked
}

impl Has {
    /// Whether they could satisfy these with what they have.
    pub fn can_meet(&self, rules: &Rules) -> bool {
        self.first_for(rules).is_some()
    }

    /// Whether these rules take the first step of something that they have. The page to sign in offers
    /// nothing that no rules take, but for a passkey.
    pub(crate) fn signs_in_with_one_of(&self, rules: &Rules) -> bool {
        let takes = |method| rules.methods.contains(&method);
        self.passkeys > 0
            || (self.has_password() && takes(Method::Password))
            || (self.gets_codes && takes(Method::EmailCode))
    }

    /// Whether they could show two things of theirs, which it takes to set up another. See
    /// [`Has::two_of_theirs`], but for a password that was set a moment ago. Not asked of whoever has a
    /// second step: with a first one that is taken, they lack nothing.
    pub(crate) fn shows_two_without_step(&self) -> bool {
        self.passkeys > 0 || (self.has_password() && self.gets_codes)
    }

    /// Whether they have a password, and an address to type it with.
    fn has_password(&self) -> bool {
        self.password_since.is_some() && self.address
    }

    /// Whether they can still sign in with this, and do so as each of their organizations wants or then
    /// set up what is missing there. Nothing is removed that would make this false: see
    /// [`MeansChange`].
    pub fn lets_them_in(&self, belongs_to: &[RulesRow]) -> bool {
        if self.passkeys > 0 {
            return true;
        }
        let asked = asked_of_own(belongs_to);
        let needs_two = asked.iter().any(|(_, rules)| rules.asks_for_two());
        let takes_codes = asked
            .iter()
            .any(|(_, rules)| rules.methods.contains(&Method::EmailCode));
        let first = self.has_password() || (self.gets_codes && takes_codes);
        first && (!needs_two || self.second_step)
    }

    /// The oldest of what they proved that makes two things of theirs, where an organization asks for
    /// something that they do not have. Of several such pairs the latest counts.
    ///
    /// A passkey is two things. So are a password and a second step, a code by mail and a second step,
    /// and a password and a code by mail. A password alone is one, unless it was set a moment ago.
    /// Whoever has a second step shows it, and nothing but a passkey stands in for it.
    pub(crate) fn two_of_theirs(
        &self,
        proofs: &[ProofRow],
        now: OffsetDateTime,
    ) -> Option<OffsetDateTime> {
        let latest = |is: &dyn Fn(Proven) -> bool| {
            let of_it = proofs.iter().filter(|proof| is(proof.proven));
            of_it.map(|proof| proof.at).max()
        };
        let signed_in = |by| latest(&move |proven| proven == Proven::SignIn(by));
        let second = latest(&|proven| matches!(proven, Proven::SecondStep(_)));
        let password = signed_in(SignedInBy::Password);
        let code = signed_in(SignedInBy::EmailCode);
        let both =
            |one: Option<OffsetDateTime>, other: Option<OffsetDateTime>| Some(one?.min(other?));
        let is_new = |since| now - since < PASSWORD_IS_NEW_FOR;
        [
            signed_in(SignedInBy::Passkey),
            both(password, second),
            both(code, second),
            both(password, code).filter(|_| !self.second_step),
            password.filter(|_| !self.second_step && self.password_since.is_some_and(is_new)),
        ]
        .into_iter()
        .flatten()
        .max()
    }
}

/// Something of theirs that someone can show on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Passkey,
    Password,
    EmailCode,
    /// The digits of their app, or a recovery code.
    SecondStep,
}

/// Something that someone can set up for themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetUp {
    Passkey,
    Password,
    SecondStep,
    /// That an address is theirs, which a password and codes by mail need.
    Address,
}

/// What gets someone further who was refused for want of a proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// They have it, and did not show it.
    Show(Show),
    /// They have nothing that is enough, and can set this up.
    SetUp(SetUp),
}

impl Has {
    /// Whether these rules take nothing that they have or could set up. An outside login is not theirs,
    /// so nothing is said of rules that take nothing else (ticket 44), and rules that let nobody in at
    /// all have to be mended first. An address that they did not show yet does not help them: they may
    /// not get what is sent there.
    pub fn is_kept_out_by(&self, rules: &Rules) -> bool {
        let without = Self {
            to_show: false,
            ..*self
        };
        rules.fault().is_none()
            && !rules.take_nothing_own()
            && without.next_for(rules, &Missing::SignIn).is_none()
    }

    /// The first of their own means that these rules take.
    fn first_for(&self, rules: &Rules) -> Option<Show> {
        let has_two = !rules.second_step || self.second_step;
        let (password, code) = (self.has_password() && has_two, self.gets_codes && has_two);
        [
            (Method::Passkey, self.passkeys > 0, Show::Passkey),
            (Method::Password, password, Show::Password),
            (Method::EmailCode, code, Show::EmailCode),
        ]
        .into_iter()
        .find(|(method, has, _)| *has && rules.methods.contains(method))
        .map(|(_, _, show)| show)
    }

    /// What opens an organization that said that this is missing. It is exactly what that one asks for,
    /// and nothing more. None when there is nothing they can do about it themselves.
    pub fn next_for(&self, rules: &Rules, missing: &Missing) -> Option<Next> {
        if rules.unread {
            return None;
        }
        let rules = rules.or_usual();
        if *missing == Missing::SecondStep && self.second_step {
            return Some(Next::Show(Show::SecondStep));
        }
        if let Some(show) = self.first_for(&rules) {
            return Some(Next::Show(show));
        }
        let one_step = Rules {
            second_step: false,
            ..rules.clone()
        };
        let mut with_address = [Method::Password, Method::EmailCode].iter();
        let takes_address = with_address.any(|method| rules.methods.contains(method));
        if self.first_for(&one_step).is_some() {
            Some(Next::SetUp(SetUp::SecondStep))
        } else if rules.methods.contains(&Method::Passkey) {
            Some(Next::SetUp(SetUp::Passkey))
        } else if rules.methods.contains(&Method::Password) && self.address {
            Some(Next::SetUp(SetUp::Password))
        } else if !self.address && self.to_show && takes_address {
            Some(Next::SetUp(SetUp::Address))
        } else {
            None
        }
    }

    /// Which of these opens this organization, each shown by itself. With either, whoever has a second step
    /// is asked for that too. A passkey is no part of it: that is offered to everyone.
    pub fn enough_there(&self, there: &RulesRow) -> Takes {
        self.enough(|shown| there.rules.take(there.organization, shown).is_ok())
    }

    /// The same for [`crate::decide_fully_signed_in`], which is asked with a session in which it was shown at
    /// this moment.
    pub fn enough_for_own(&self, belongs_to: &[RulesRow], now: OffsetDateTime) -> Takes {
        self.enough(|shown| {
            let shown = shown.iter().map(|proven| ProofRow::new(*proven, now));
            let session = SessionRow {
                person_disabled_at: None,
                revoked_at: None,
                expires_at: now + Duration::HOUR,
                last_seen_at: now,
                idle: Duration::ZERO,
                seen_in: Vec::new(),
                proofs: shown.collect(),
            };
            session.fully_signed_in(belongs_to, self, now).is_ok()
        })
    }

    fn enough(&self, is_enough: impl Fn(&[Proven]) -> bool) -> Takes {
        let by = |by| {
            let second = self.second_step.then_some(SecondStep::Totp);
            let shown = [Proven::SignIn(by)].into_iter();
            let shown: Vec<_> = shown.chain(second.map(Proven::SecondStep)).collect();
            is_enough(&shown)
        };
        Takes {
            password: self.has_password() && by(SignedInBy::Password),
            email_code: self.gets_codes && by(SignedInBy::EmailCode),
        }
    }

    /// What to ask someone for next, until [`crate::decide_fully_signed_in`] agrees. `recent` is what
    /// they showed lately. Nothing in it is asked for again, so this comes to an end. None when they have
    /// nothing else that would do.
    pub fn next_of_own(&self, belongs_to: &[RulesRow], recent: &[Proven]) -> Option<Show> {
        let shown = |by| recent.contains(&Proven::SignIn(by));
        let passkey = shown(SignedInBy::Passkey);
        let (password, code) = (shown(SignedInBy::Password), shown(SignedInBy::EmailCode));
        let mut proofs = recent.iter();
        let second = proofs.any(|proven| matches!(proven, Proven::SecondStep(_)));
        if self.second_step && (password || code) && !second {
            return Some(Show::SecondStep);
        }
        let is_new = |show: &Show| match show {
            Show::Passkey => !passkey,
            Show::Password => !password,
            Show::EmailCode => !code,
            // It is asked for above, and is the first of nothing.
            Show::SecondStep => false,
        };
        let asked = asked_of_own(belongs_to);
        let wanted = asked.iter().filter_map(|(_, rules)| {
            let takes = |method| rules.methods.contains(&method);
            let one = (password && takes(Method::Password)) || (code && takes(Method::EmailCode));
            let is_met =
                (passkey && takes(Method::Passkey)) || (one && (second || !rules.second_step));
            (!is_met).then(|| self.first_for(rules)).flatten()
        });
        if let Some(show) = wanted.into_iter().find(is_new) {
            return Some(show);
        }
        // Two things of theirs, whichever they are, or a passkey, which is two.
        let usual = Rules {
            second_step: false,
            ..Rules::default()
        };
        let mail = Rules {
            methods: BTreeSet::from([Method::EmailCode]),
            ..usual.clone()
        };
        let all = [usual, mail];
        let mut all = all.iter().filter_map(|rules| self.first_for(rules));
        all.find(is_new).filter(|_| !passkey)
    }
}

/// How a recovery came about, and what was shown since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryRow {
    /// The link was made at the machine itself, for whoever runs it to pass on.
    pub printed: bool,
    /// The organizations whose admins have started a recovery for them in the last hour. None for a link
    /// that no admin started.
    pub vouched_by: BTreeSet<OrganizationId>,
    /// Whether they showed a second step on the page of this link, in this browser.
    pub shown: Option<SecondStep>,
}

/// What someone with a recovery link has to show before it lets them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryNeeds {
    /// The digits of their app, or a recovery code. An admin of each organization that asks for two
    /// steps can stand in for it.
    SecondStep,
    /// They have no second step, so an admin has to start it.
    AnAdmin,
    /// Nor do they belong to an organization whose admin could. No link helps: an invitation does.
    AnInvitation,
}

/// What a recovery link is short of. None when it is enough.
///
/// The link shows that they read the mail of their address, which is one thing. Where an organization
/// asks for two, or they set up a second step themselves, it takes that second step, or an admin who
/// knows that it is them. An admin speaks for their own organization and for no other: otherwise the
/// admin of one could have someone let in to another.
///
/// For whoever belongs nowhere nobody can stand in. That somebody reads the mail of an address says nothing
/// of who had it before: an organization gives the mailbox of whoever left to the next one.
pub fn recovery_needs(
    belongs_to: &[RulesRow],
    has: &Has,
    recovery: &RecoveryRow,
) -> Option<RecoveryNeeds> {
    if recovery.printed || recovery.shown.is_some() {
        return None;
    }
    let vouches = |row: &RulesRow| recovery.vouched_by.contains(&row.organization);
    let mut who_ask = belongs_to.iter().filter(|row| row.of_own().asks_for_two());
    let all_who_ask = who_ask.all(vouches);
    let someone = belongs_to.iter().any(vouches);
    if all_who_ask && (someone || (!belongs_to.is_empty() && !has.second_step)) {
        None
    } else if has.second_step || has.recovery_codes > 0 {
        Some(RecoveryNeeds::SecondStep)
    } else if belongs_to.is_empty() {
        Some(RecoveryNeeds::AnInvitation)
    } else {
        Some(RecoveryNeeds::AnAdmin)
    }
}

/// Ways to sign in besides a passkey: which of them any organization here takes, or which are enough.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Takes {
    pub password: bool,
    pub email_code: bool,
}

/// What a password that someone typed is held against.
#[derive(Clone, PartialEq, Eq)]
pub struct KeptPassword {
    /// Whose the address is. None when it is nobody's.
    pub person: Option<PersonId>,
    pub hash: Option<String>,
    pub version: MeansVersion,
}

/// What someone proved before they are asked for the second step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstStep {
    pub person: PersonId,
    /// A password or a code by mail.
    pub by: SignedInBy,
    pub proven_at: OffsetDateTime,
    pub version: MeansVersion,
    /// Where they were going, with the organization that they chose to go through.
    pub request: Option<RequestId>,
    pub through: Option<OrganizationId>,
}

/// The secret of someone's authenticator app, sealed.
#[derive(Clone, PartialEq, Eq)]
pub struct KeptTotp {
    pub id: Uuid,
    pub sealed: Vec<u8>,
}

/// What a code by mail is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeFor {
    SignIn,
    /// To show that an address is theirs.
    Verify,
    /// To sign up to an app, or to sign in for whoever is here already.
    SignUp,
    /// To join an organization by an account at its outside login.
    Join,
}

impl CodeFor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SignIn => "sign_in",
            Self::Verify => "verify",
            Self::SignUp => "sign_up",
            Self::Join => "join",
        }
    }
}

/// Six digits to send. For a sign-in nobody has looked yet whether anyone has the address.
#[derive(Clone)]
pub struct MailedCode {
    pub id: Uuid,
    pub browser: [u8; 32],
    pub address: String,
    pub purpose: CodeFor,
    /// Who asked to show that the address is theirs.
    pub person: Option<PersonId>,
    /// The app that somebody signs up to.
    pub app: Option<AppId>,
    /// The account that somebody new came with, by the id that it waits under.
    pub account: Option<Uuid>,
    /// The digits, sealed for this id.
    pub sealed: Vec<u8>,
}

/// A code that is being tried, which was counted.
#[derive(Clone, PartialEq, Eq)]
pub struct TriedCode {
    pub address: String,
    pub person: Option<PersonId>,
    pub app: Option<AppId>,
    pub sealed: Vec<u8>,
}

/// A code that was right, and is used up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsedCode {
    /// Who had the address that it went to when it was used up.
    pub whose: Option<(PersonId, MeansVersion)>,
}

/// A code that is to be sent now.
#[derive(Clone, PartialEq, Eq)]
pub struct CodeToSend {
    pub to: String,
    pub purpose: CodeFor,
    pub sealed: Vec<u8>,
    pub expires_at: OffsetDateTime,
    /// Whether an organization of theirs lets them sign in with it.
    pub is_taken: bool,
    /// Where nobody has the address, the letter is written all the same and thrown away.
    pub has_somebody: bool,
    /// For somebody who signs up. They get a letter whether they are known or not.
    pub signs_up: Option<LetterToSignUp>,
    /// The title of the organization that somebody new joins. Who has the address already is not looked at, and the
    /// letter is the same for everybody.
    pub joins: Option<String>,
}

/// What only the letter may say, since whoever reads it has the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LetterToSignUp {
    /// The app's title.
    pub to: String,
    /// They sign in here with the address already.
    pub is_known: bool,
}

/// Someone who is to be sent a recovery link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToRecover {
    pub person: PersonId,
    /// Shown to be theirs.
    pub address: String,
    pub name: String,
    /// What the link will be short of.
    pub needs: Option<RecoveryNeeds>,
    /// How long it is good for.
    pub lasts: Duration,
}

/// Someone who holds a recovery link that works.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovering {
    pub person: PersonId,
    pub name: String,
    /// Where to write that they came back. None when no address was shown to be theirs.
    pub address: Option<String>,
    pub has: Has,
    pub needs: Option<RecoveryNeeds>,
    pub shown: Option<SecondStep>,
    /// Whether an organization of theirs takes a password.
    pub takes_password: bool,
    /// The titles of the organizations that take a passkey too once they are back. There they are an
    /// owner, and no owner has anything that the rules take, as where only a code by email is taken and
    /// no mail is sent. Only a link from the machine itself does that.
    pub opens: Vec<String>,
    /// Whether they were brought from another login and have not signed in here yet.
    pub is_first: bool,
    /// The accounts at other servers that get somebody in as them. None are told while something is needed.
    pub accounts: Vec<ConnectedAccount>,
}

impl Recovering {
    /// Whether there is nothing that they signed in with before, so that nobody asks them what becomes of it.
    pub fn has_nothing_before(&self) -> bool {
        let Has {
            passkeys,
            password_since,
            second_step,
            ..
        } = self.has;
        self.is_first
            && passkeys == 0
            && password_since.is_none()
            && !second_step
            && self.accounts.is_empty()
    }

    /// Whether their second step goes. Whoever comes back with a password would be asked for one that
    /// they have just been unable to show, and their app stays only when they have shown it.
    pub fn loses_step(&self, with_password: bool, keeps_old: bool) -> bool {
        self.has.second_step
            && self.shown != Some(SecondStep::Totp)
            && (with_password || !keeps_old)
    }

    /// Whether a password that they had gives way to another.
    pub fn replaces_password(&self, with_password: bool) -> bool {
        with_password && self.has.password_since.is_some()
    }

    /// Whether anything goes that someone may have got in with. Then whoever did is out.
    pub fn takes_away(&self, with_password: bool, keeps_old: bool) -> bool {
        !keeps_old
            || self.replaces_password(with_password)
            || self.loses_step(with_password, keeps_old)
    }
}

/// What someone who recovers, or is new, signs in with from now on. Not to be printed, for the hash in it.
#[derive(Clone)]
pub enum NewMeans {
    Passkey(NewPasskey),
    /// The hash of a password.
    Password(String),
}

impl NewMeans {
    pub fn is_password(&self) -> bool {
        matches!(self, Self::Password(_))
    }
}

/// A key that goes back to someone: they made it, or it was made with one that does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnKey {
    /// The name of the agent that has it.
    pub agent: String,
    /// The title of the organization.
    pub place: String,
}

/// When somebody last came back by a recovery, for as long as their own pages say so.
pub fn recovered_lately(at: Option<OffsetDateTime>, now: OffsetDateTime) -> Option<OffsetDateTime> {
    at.filter(|at| now - *at < RECOVERY_IS_SHOWN_FOR)
}

/// How a recovery ends.
#[derive(Clone)]
pub struct RecoverWith {
    pub link: [u8; 32],
    pub browser: [u8; 32],
    pub person: PersonId,
    pub means: NewMeans,
    /// Whether what they had goes on working, but for what the new way in takes the place of. Otherwise
    /// all of it goes, and so do the sign-ins to apps that would outlast signing out and the keys that
    /// go back to them: the person says that someone else may have had their things. None when nobody asked
    /// them, because there was nothing ([`Recovering::has_nothing_before`]).
    pub keeps_old: Option<bool>,
    /// The letter that says so.
    pub letter: Option<NewJob>,
}

/// One of a person's passkeys, as they see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptPasskey {
    pub id: Uuid,
    pub name: String,
    pub created_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
}

/// One of a person's addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnAddress {
    pub id: Uuid,
    pub address: String,
    pub is_verified: bool,
    /// Whether they gave it themselves, and not only an organization that shows it.
    pub is_given: bool,
    /// Their organizations that show it as theirs.
    pub shown_by: Vec<ShownBy>,
}

/// An organization that shows an address of somebody's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownBy {
    pub organization: OrganizationId,
    pub title: String,
    /// Whether they said there that it is theirs, by joining with it or later. Until then its apps are not
    /// told it.
    pub is_said: bool,
}

/// One of a person's organizations, for their own page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnPlace {
    pub title: String,
    pub rules: Rules,
}

/// All that a person can sign in with, for their own page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnMeans {
    pub name: String,
    pub has: Has,
    pub passkeys: Vec<KeptPasskey>,
    pub addresses: Vec<OwnAddress>,
    pub belongs_to: Vec<RulesRow>,
    pub places: Vec<OwnPlace>,
    /// When their recovery codes were made, all at once.
    pub codes_made_at: Option<OffsetDateTime>,
    pub recovered_at: Option<OffsetDateTime>,
}

impl OwnMeans {
    /// Whether an organization of theirs lets them sign in this way.
    pub fn takes(&self, method: Method) -> bool {
        let mut rules = self.belongs_to.iter().map(|row| &row.rules);
        rules.any(|rules| rules.or_usual().methods.contains(&method))
    }

    /// The titles of those that take this way in, and of those that do not. None where all of them do,
    /// since there is nothing to tell apart.
    pub fn taken_by(&self, method: Method) -> Option<(Vec<&str>, Vec<&str>)> {
        let (mut by, mut not_by) = (Vec::new(), Vec::new());
        for place in &self.places {
            let takes = place.rules.or_usual().methods.contains(&method);
            let side = if takes { &mut by } else { &mut not_by };
            side.push(place.title.as_str());
        }
        (!not_by.is_empty()).then_some((by, not_by))
    }

    /// Which organizations would have them set something up before they are let in again, with only this
    /// left, and what. Those that do so already are not among them. Nobody is, when so little is left
    /// that it would not be removed.
    pub fn asks_then(&self, left: &Has) -> Vec<(&str, SetUp)> {
        if !left.lets_them_in(&self.belongs_to) {
            return Vec::new();
        }
        let asks = |place: &'_ OwnPlace| {
            let rules = place.rules.or_usual();
            if !self.has.can_meet(&rules) || left.can_meet(&rules) {
                return None;
            }
            match left.next_for(&place.rules, &Missing::SignIn) {
                Some(Next::SetUp(what)) => Some(what),
                _ => None,
            }
        };
        let places = self.places.iter();
        places
            .filter_map(|place| Some((place.title.as_str(), asks(place)?)))
            .collect()
    }
}

/// What a person changes about their own way in. Not to be printed, for the hashes in it.
#[derive(Clone)]
pub enum MeansChange {
    RenamePasskey {
        id: Uuid,
        name: String,
    },
    RemovePasskey {
        id: Uuid,
    },
    /// Its hash.
    SetPassword {
        hash: String,
    },
    RemovePassword,
    /// An account at another server that they connected, or somebody else did in a session of theirs.
    TakeAccountOff {
        id: Uuid,
    },
    /// The secret of an app, which counts for nothing until it was seen to work. It belongs to the
    /// session that it is shown in, and no other is shown it.
    BeginTotp {
        id: Uuid,
        sealed: Vec<u8>,
    },
    /// Its digits were right, in the session that began it. It takes the place of the one before, and
    /// the codes that of theirs.
    ConfirmTotp {
        id: Uuid,
        half_minute: i64,
        codes: Vec<[u8; 32]>,
    },
    RemoveSecondStep,
    /// In place of those that were made then, and of no others: a page that is loaded again sends its
    /// form again, and must not end the codes that someone has just written down.
    NewRecoveryCodes {
        codes: Vec<[u8; 32]>,
        replaces: Option<OffsetDateTime>,
    },
    /// A code that was sent there came back. With it they say that it is theirs, to the organizations that the
    /// page named which they asked for the code on, and to no other that shows it by now.
    VerifyAddress {
        address: String,
        to: Vec<OrganizationId>,
    },
    /// They say to an organization that the address which it shows of them is theirs, and have shown it before.
    /// Whoever joined with it has said so already. Until then its apps are not told it.
    SayAddress {
        address: String,
        to: OrganizationId,
    },
}

/// What came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    /// With what it left, for what they show by it.
    Done(MeansVersion),
    /// It would have left them no way to sign in, so nothing was done.
    LastWayIn,
    /// One of their organizations has everybody come through its outside login, and no other owner who is named there gets
    /// in without it. So nothing was done, whatever else opens for them elsewhere.
    LastNamedOwner,
    /// There is no such thing of theirs, or not any more.
    Gone,
    /// It was done before, by the same form or another.
    DoneBefore,
    /// Someone else has shown that this address is theirs.
    Taken,
    /// Their session has ended since, or they were disabled.
    SessionOver,
}

/// What `signin` needs of the database for them.
pub trait Means: Storage {
    /// Whom this try is about, when they signed in before in the browser that it comes from. Those go
    /// first where people wait for their password to be looked at.
    fn who_is_known_there(
        &self,
        attempt: &Attempt<'_>,
    ) -> impl Future<Output = Result<Option<PersonId>, Self::Error>> + Send;

    /// The password of whoever has this address. The same work whether anyone does.
    fn password_of(
        &self,
        address: &str,
    ) -> impl Future<Output = Result<KeptPassword, Self::Error>> + Send;

    /// Keeps a new hash of the same password in place of one that was made elsewhere. Nothing happens
    /// when the password was changed meanwhile.
    fn hash_password_again(
        &self,
        person: PersonId,
        was: &str,
        becomes: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Whose address this is, if they have shown that.
    fn person_at(
        &self,
        address: &str,
    ) -> impl Future<Output = Result<Option<(PersonId, MeansVersion)>, Self::Error>> + Send;

    fn has(&self, person: PersonId) -> impl Future<Output = Result<Has, Self::Error>> + Send;

    fn keep_first_step(
        &self,
        browser: [u8; 32],
        step: &FirstStep,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Uuid, Self::Error>> + Send;

    /// What was proven in this browser. None when it took too long, or was used.
    fn first_step(
        &self,
        id: Uuid,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<FirstStep>, Self::Error>> + Send;

    /// Takes it out, once.
    fn take_first_step(
        &self,
        id: Uuid,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// The app whose digits count.
    fn totp(
        &self,
        person: PersonId,
    ) -> impl Future<Output = Result<Option<KeptTotp>, Self::Error>> + Send;

    /// The one that is being set up in this very session. Never one that was begun in another, not even
    /// in one that this took the place of: whoever began that has seen it.
    fn begun_totp(
        &self,
        by: &FullySignedIn,
    ) -> impl Future<Output = Result<Option<KeptTotp>, Self::Error>> + Send;

    /// Digits of this half minute count once, and none from before do after it. None when they do not.
    fn use_totp(
        &self,
        person: PersonId,
        id: Uuid,
        half_minute: i64,
    ) -> impl Future<Output = Result<Option<MeansVersion>, Self::Error>> + Send;

    /// Uses up a recovery code of theirs. None when it is none, or was used before.
    fn use_recovery_code(
        &self,
        person: PersonId,
        code: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<MeansVersion>, Self::Error>> + Send;

    /// Keeps a code and queues sending it. The same whether anyone has the address. It goes in turn with
    /// what others ask for, by where it is asked `from` if no person is known.
    fn keep_code(
        &self,
        code: &MailedCode,
        job: &NewJob,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The code to hold against what was typed. It counts the try, and gives none after the fifth.
    fn try_code(
        &self,
        id: Uuid,
        browser: [u8; 32],
        purpose: CodeFor,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<TriedCode>, Self::Error>> + Send;

    /// Uses the code up, once. None when it does not count any more. Whoever has the address loses it only
    /// before that or after it: see [`UsedCode`].
    fn use_code(
        &self,
        id: Uuid,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<UsedCode>, Self::Error>> + Send;

    fn own_means(
        &self,
        person: PersonId,
    ) -> impl Future<Output = Result<OwnMeans, Self::Error>> + Send;

    /// Notes that they go on to an app without saying whether an address is theirs, for as long as this session
    /// lasts. It asks nothing about the address, so that whoever runs the app learns nothing from it either.
    fn leave_address_out(
        &self,
        person: PersonId,
        session: SessionId,
        app: AppId,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Makes a change for someone who has shown all that it takes to be them. When it takes something
    /// away, or changes the password, it ends all their other sessions, the recovery links that wait and
    /// any second step that was begun.
    fn change_means(
        &self,
        by: &FullySignedIn,
        change: &MeansChange,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Changed, Self::Error>> + Send;

    /// Queues looking for whoever has an address, and sending them a link. Nobody has looked yet. As with a
    /// code, it goes in turn.
    fn ask_recovery(
        &self,
        job: &NewJob,
        from: Option<CameFrom>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Starts a recovery for a member: `job` finds an address of their own and sends the link there. The
    /// answer does not say whether they have one. It says that someone else knows them, so it is refused
    /// to themselves and to a key that they made. There are as many a day as there are letters to one address.
    fn start_recovery(
        &self,
        by: &Acting,
        member: MembershipId,
        job: &NewJob,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Stops what was started for a member here: no letter goes out any more, and no link of it works. What
    /// they asked for themselves, or was started in another organization, goes on. Where nothing was started
    /// here lately, nothing is written to the log.
    fn stop_recovery(
        &self,
        by: &Acting,
        member: MembershipId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Whom a recovery link is for. None when it does not work any more: it was used, its time is over,
    /// the address that it went to is not theirs any more, or it was printed for an owner who is none
    /// now.
    fn recovering(
        &self,
        link: [u8; 32],
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<Recovering>, Self::Error>> + Send;

    /// The keys that go back to someone in all their organizations and work now.
    fn own_keys(
        &self,
        person: PersonId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<OwnKey>, Self::Error>> + Send;

    /// Notes that a second step was shown on the page of a link, for this browser alone.
    fn shown_in_recovery(
        &self,
        link: [u8; 32],
        browser: [u8; 32],
        person: PersonId,
        step: SecondStep,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Uses the link up, with every other of the person's, and keeps what they sign in with now. None as
    /// [`Means::recovering`] is, or while the link is short of something, or when they were not asked what
    /// becomes of what they had and there is something by now. Then nothing is done, and the link works on.
    fn recover(
        &self,
        recovery: &RecoverWith,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<MeansVersion>, Self::Error>> + Send;
}

/// Who started a recovery for someone in an organization, and for whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StartedBy {
    pub organization: OrganizationId,
    pub membership: MembershipId,
    /// Whether it is only for somebody whom a move brought and who has not come yet. When they came before the letter
    /// goes out, none does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unless_come: bool,
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use time::macros::datetime;

    use super::*;
    use crate::OutsideLogin;

    const NOW: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);

    fn row(methods: &[Method], second_step: bool) -> RulesRow {
        RulesRow {
            organization: OrganizationId::new(),
            rules: Rules {
                methods: methods.iter().copied().collect(),
                second_step,
                ..Rules::default()
            },
        }
    }

    fn password() -> Has {
        Has {
            password_since: Some(NOW - Duration::DAY),
            address: true,
            gets_codes: true,
            ..Has::default()
        }
    }

    #[test]
    fn a_password_or_a_code_is_offered_only_where_it_is_enough() {
        use Method::*;
        let usual = row(&[Passkey, Password], true);
        let passkey = row(&[Passkey], false);
        let one_step = row(&[Passkey, Password, EmailCode], false);
        let two_steps = row(&[Passkey, Password, EmailCode], true);
        let codes = row(&[Passkey, EmailCode], false);
        let unread = RulesRow {
            rules: Rules {
                unread: true,
                ..one_step.rules.clone()
            },
            ..one_step
        };
        let both = Has {
            passkeys: 1,
            ..password()
        };
        let with_step = Has {
            second_step: true,
            ..both
        };
        let nothing = Has {
            passkeys: 1,
            ..Has::default()
        };
        let no_mail = Has {
            gets_codes: false,
            ..both
        };
        let said = |ways: Takes| (ways.password, ways.email_code);
        for (has, there, is_enough) in [
            (both, &usual, (false, false)),
            (with_step, &usual, (true, false)),
            (both, &passkey, (false, false)),
            (with_step, &passkey, (false, false)),
            (both, &one_step, (true, true)),
            (no_mail, &one_step, (true, false)),
            (nothing, &one_step, (false, false)),
            (both, &two_steps, (false, false)),
            (with_step, &two_steps, (true, true)),
            (both, &codes, (false, true)),
        ] {
            assert_eq!(
                said(has.enough_there(there)),
                is_enough,
                "{has:?} {there:?}"
            );
            let own = has.enough_for_own(std::slice::from_ref(there), NOW);
            assert_eq!(said(own), is_enough, "{has:?} {there:?}");
        }
        // Rules that cannot be read shut their organization. What can be read of them goes on counting for
        // how its people change the way they sign in.
        assert_eq!(with_step.enough_there(&unread), Takes::default());
        let own = with_step.enough_for_own(std::slice::from_ref(&unread), NOW);
        assert_eq!(said(own), (true, true));
        // To change how they sign in, it has to be enough for each of theirs.
        let own = with_step.enough_for_own(&[usual.clone(), passkey], NOW);
        assert_eq!(own, Takes::default());
        assert!(with_step.enough_for_own(&[usual], NOW).password);
    }

    #[test]
    fn what_is_left_has_to_let_them_in() {
        use Method::*;
        let usual = row(&[Passkey, Password], true);
        let one_step = row(&[Password], false);
        let codes = row(&[Passkey, EmailCode], false);
        let outside = row(&[OutsideLogin], false);
        let passkey = Has {
            passkeys: 1,
            ..Has::default()
        };
        let address = Has {
            address: true,
            gets_codes: true,
            ..Has::default()
        };
        let with_step = Has {
            second_step: true,
            ..password()
        };
        let no_address = Has {
            address: false,
            gets_codes: false,
            ..with_step
        };
        for (has, belongs_to, is_in) in [
            (passkey, vec![&usual], true),
            (passkey, vec![&one_step], true),
            (passkey, vec![], true),
            (Has::default(), vec![&usual], false),
            (Has::default(), vec![], false),
            (password(), vec![&usual], false),
            (password(), vec![&one_step], true),
            (password(), vec![&one_step, &usual], false),
            (password(), vec![&outside], false),
            (with_step, vec![&one_step, &usual], true),
            (with_step, vec![], true),
            (no_address, vec![&usual], false),
            (address, vec![&codes], true),
            (address, vec![&one_step], false),
            (address, vec![&codes, &usual], false),
            (Has::default(), vec![&codes], false),
        ] {
            let belongs_to: Vec<_> = belongs_to.into_iter().cloned().collect();
            assert_eq!(
                has.lets_them_in(&belongs_to),
                is_in,
                "{has:?} {belongs_to:?}"
            );
        }
        // Where no mail is sent a code is no way in, and all else is as it was.
        let unsent = |has| Has {
            gets_codes: false,
            ..has
        };
        let strict = row(&[EmailCode], true);
        assert!(with_step.can_meet(&strict.rules) && !unsent(with_step).can_meet(&strict.rules));
        assert!(!no_address.can_meet(&usual.rules));
        assert!(!unsent(address).lets_them_in(std::slice::from_ref(&codes)));
        assert!(unsent(password()).lets_them_in(&[codes]));
        assert!(unsent(with_step).lets_them_in(std::slice::from_ref(&usual)));
        assert!(unsent(passkey).lets_them_in(&[usual]));
    }

    #[test]
    fn whoever_could_set_up_what_is_missing_is_not_kept_out() {
        use Method::*;
        let passkey = Has {
            passkeys: 1,
            ..Has::default()
        };
        let address = Has {
            address: true,
            ..passkey
        };
        let gets_codes = Has {
            gets_codes: true,
            ..address
        };
        let no_time = Rules {
            idle_minutes: 0,
            ..row(&[EmailCode], false).rules
        };
        for (rules, has, kept_out) in [
            (row(&[EmailCode], true).rules, address, true),
            (row(&[EmailCode], true).rules, gets_codes, false),
            (row(&[EmailCode, Passkey], true).rules, passkey, false),
            (row(&[Password], true).rules, passkey, true),
            (row(&[Password], true).rules, address, false),
            (row(&[EmailCode, OutsideLogin], true).rules, address, true),
            (row(&[OutsideLogin], true).rules, address, false),
            (row(&[], true).rules, address, false),
            (no_time, address, false),
            (Rules::unreadable(), address, false),
        ] {
            assert_eq!(has.is_kept_out_by(&rules), kept_out, "{rules:?} {has:?}");
        }
    }

    #[test]
    fn what_each_organization_takes_is_told_where_they_differ() {
        use Method::*;
        let own = |has: Has, rules: &[(&str, &RulesRow)]| OwnMeans {
            name: "Robin".to_owned(),
            has,
            passkeys: vec![],
            addresses: vec![],
            belongs_to: rules.iter().map(|(_, row)| (*row).clone()).collect(),
            places: rules
                .iter()
                .map(|(title, row)| OwnPlace {
                    title: (*title).to_owned(),
                    rules: row.rules.clone(),
                })
                .collect(),
            codes_made_at: None,
            recovered_at: None,
        };
        let usual = row(&[Passkey, Password], true);
        let keys = row(&[Passkey], false);
        let one_step = row(&[Password], false);
        let codes = row(&[EmailCode], true);
        let outside = row(&[OutsideLogin], false);
        let unread = RulesRow {
            rules: Rules::unreadable(),
            ..row(&[], false)
        };
        let all = Has {
            passkeys: 1,
            second_step: true,
            recovery_codes: 3,
            ..password()
        };
        let means = own(all, &[("A", &usual), ("B", &keys), ("C", &one_step)]);
        assert_eq!(means.taken_by(Passkey), Some((vec!["A", "B"], vec!["C"])));
        assert_eq!(means.taken_by(Password), Some((vec!["A", "C"], vec!["B"])));
        assert_eq!(
            means.taken_by(EmailCode),
            Some((vec![], vec!["A", "B", "C"]))
        );
        assert!(means.takes(Passkey) && means.takes(Password) && !means.takes(EmailCode));
        let same = own(all, &[("A", &usual), ("B", &usual)]);
        assert_eq!(
            (same.taken_by(Passkey), same.taken_by(Password)),
            (None, None)
        );

        let no_passkey = Has { passkeys: 0, ..all };
        let no_password = Has {
            password_since: None,
            ..all
        };
        let no_step = Has {
            second_step: false,
            recovery_codes: 0,
            ..all
        };
        let no_way = Has {
            passkeys: 0,
            ..no_step
        };
        let (passkey, word, step) = (SetUp::Passkey, SetUp::Password, SetUp::SecondStep);
        for (rules, left, asks) in [
            (
                vec![("A", &usual), ("B", &keys)],
                no_passkey,
                vec![("B", passkey)],
            ),
            (
                vec![("A", &usual), ("B", &one_step)],
                no_password,
                vec![("B", word)],
            ),
            (
                vec![("A", &usual), ("B", &codes)],
                no_step,
                vec![("B", step)],
            ),
            // As it was.
            (vec![("A", &usual)], no_passkey, vec![]),
            (vec![("A", &keys)], all, vec![]),
            (vec![("A", &outside), ("B", &unread)], no_password, vec![]),
            // It would not be removed.
            (vec![("A", &usual), ("B", &one_step)], no_way, vec![]),
        ] {
            assert_eq!(
                own(all, &rules).asks_then(&left),
                asks,
                "{rules:?} {left:?}"
            );
        }
        // It asks for that today already.
        let means = own(no_passkey, &[("A", &usual), ("B", &keys)]);
        let left = Has {
            recovery_codes: 0,
            ..no_passkey
        };
        assert_eq!(means.asks_then(&left), []);
    }

    #[test]
    fn a_link_by_mail_is_one_step() {
        use Method::*;
        let (strict, other) = (row(&[Passkey, Password], true), row(&[Passkey], false));
        let one_step = row(&[Password], false);
        let outside = row(&[OutsideLogin], true);
        let unread = RulesRow {
            rules: Rules::unreadable(),
            ..row(&[], false)
        };
        let nothing = password();
        let with_step = Has {
            second_step: true,
            ..nothing
        };
        let codes_left = Has {
            recovery_codes: 3,
            ..nothing
        };
        let by = |rows: &[&RulesRow]| RecoveryRow {
            vouched_by: rows.iter().map(|row| row.organization).collect(),
            ..RecoveryRow::default()
        };
        let alone = by(&[]);
        let (step, admin) = (RecoveryNeeds::SecondStep, RecoveryNeeds::AnAdmin);
        for (belongs_to, has, recovery, needs) in [
            (vec![&strict], nothing, &alone, Some(admin)),
            (vec![&strict], with_step, &alone, Some(step)),
            (vec![&strict], codes_left, &alone, Some(step)),
            (vec![&one_step], nothing, &alone, None),
            // They asked for a second step themselves.
            (vec![&one_step], with_step, &alone, Some(step)),
            (vec![&one_step], with_step, &by(&[&one_step]), None),
            (vec![&strict], nothing, &by(&[&strict]), None),
            (vec![&strict], with_step, &by(&[&strict]), None),
            // Nobody speaks for another organization.
            (vec![&strict], nothing, &by(&[&other]), Some(admin)),
            (vec![&strict, &other], nothing, &by(&[&other]), Some(admin)),
            (
                vec![&strict, &one_step],
                nothing,
                &by(&[&one_step]),
                Some(admin),
            ),
            (
                vec![&strict, &other],
                nothing,
                &by(&[&other, &strict]),
                None,
            ),
            (vec![&strict, &one_step], with_step, &by(&[&strict]), None),
            // Its rules cannot be read, so nobody knows what it asks for.
            (vec![&unread], nothing, &alone, Some(admin)),
            // It takes no means of theirs, and asks for two all the same, since they open the way to its login.
            (vec![&one_step, &outside], nothing, &alone, Some(admin)),
            (
                vec![&one_step, &outside],
                nothing,
                &by(&[&one_step]),
                Some(admin),
            ),
            (vec![&one_step, &outside], with_step, &by(&[&outside]), None),
            (vec![&outside], nothing, &by(&[&outside]), None),
            // Whoever left: their mailbox can be somebody else's now, and no admin speaks for them.
            (vec![], nothing, &alone, Some(RecoveryNeeds::AnInvitation)),
            (
                vec![],
                nothing,
                &by(&[&strict]),
                Some(RecoveryNeeds::AnInvitation),
            ),
            (vec![], with_step, &alone, Some(step)),
            (vec![&outside], nothing, &alone, Some(admin)),
        ] {
            let belongs_to: Vec<_> = belongs_to.into_iter().cloned().collect();
            let found = recovery_needs(&belongs_to, &has, recovery);
            assert_eq!(found, needs, "{belongs_to:?} {has:?} {recovery:?}");
            for enough in [
                RecoveryRow {
                    printed: true,
                    ..recovery.clone()
                },
                RecoveryRow {
                    shown: Some(SecondStep::RecoveryCode),
                    ..recovery.clone()
                },
            ] {
                assert_eq!(recovery_needs(&belongs_to, &has, &enough), None);
            }
        }
    }

    #[test]
    fn a_recovery_is_told_for_a_week() {
        let week = Duration::WEEK;
        for (ago, is_told) in [
            (Duration::ZERO, true),
            (week - Duration::SECOND, true),
            (week, false),
        ] {
            let at = Some(NOW - ago);
            assert_eq!(recovered_lately(at, NOW), at.filter(|_| is_told), "{ago}");
        }
        assert_eq!(recovered_lately(None, NOW), None);
    }

    #[test]
    fn two_things_are_two_and_as_old_as_the_older() {
        let proof = |(proven, minutes): &(Proven, i64)| {
            ProofRow::new(*proven, NOW - Duration::minutes(*minutes))
        };
        let passkey = Proven::SignIn(SignedInBy::Passkey);
        let typed = Proven::SignIn(SignedInBy::Password);
        let mailed = Proven::SignIn(SignedInBy::EmailCode);
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(OutsideLogin::only(
            OrganizationId::new(),
        )));
        let digits = Proven::SecondStep(SecondStep::Totp);
        let set = |minutes| Has {
            password_since: Some(NOW - Duration::minutes(minutes)),
            ..password()
        };
        for (proofs, has, since) in [
            (vec![(passkey, 3)], set(999), Some(3)),
            (vec![(typed, 3)], set(999), None),
            (vec![(mailed, 3)], set(999), None),
            (vec![(digits, 3)], set(999), None),
            (vec![(outside, 3), (digits, 1)], set(999), None),
            (vec![(outside, 3), (typed, 1)], set(999), None),
            (vec![(typed, 3), (digits, 1)], set(999), Some(3)),
            (vec![(mailed, 1), (digits, 2)], set(999), Some(2)),
            (vec![(typed, 5), (mailed, 1)], set(999), Some(5)),
            (
                vec![(typed, 5), (mailed, 1), (passkey, 2)],
                set(999),
                Some(2),
            ),
            // Nothing but a password, right after it was set.
            (vec![(typed, 3)], set(14), Some(3)),
            (vec![(typed, 3)], set(15), None),
            (vec![(typed, 14)], set(14), Some(14)),
            (vec![(typed, 3), (digits, 1)], set(3), Some(3)),
            (vec![(mailed, 4), (digits, 5)], set(3), Some(5)),
            (vec![(passkey, 4)], set(3), Some(4)),
            (vec![(mailed, 3)], set(1), None),
        ] {
            let proofs: Vec<_> = proofs.iter().map(proof).collect();
            let since = since.map(|minutes| NOW - Duration::minutes(minutes));
            assert_eq!(has.two_of_theirs(&proofs, NOW), since, "{proofs:?} {has:?}");
        }
    }

    /// An organization that takes a password or a code lets in whoever has shown an address to be theirs.
    #[test]
    fn whoever_has_no_address_yet_is_asked_to_show_one() {
        use Method::*;
        let nothing = Has::default();
        let to_show = Has {
            to_show: true,
            ..nothing
        };
        let with_address = Has {
            address: true,
            gets_codes: true,
            ..to_show
        };
        let method = Missing::Method(BTreeSet::new());
        let address = Some(Next::SetUp(SetUp::Address));
        for (methods, has, next) in [
            (&[Password][..], to_show, address),
            (&[EmailCode], to_show, address),
            (&[Password, EmailCode], to_show, address),
            (&[Password], nothing, None),
            (&[EmailCode], nothing, None),
            // A passkey takes none, and an outside login is no matter of theirs.
            (
                &[Passkey, Password],
                to_show,
                Some(Next::SetUp(SetUp::Passkey)),
            ),
            (&[OutsideLogin], to_show, None),
            (
                &[Password],
                with_address,
                Some(Next::SetUp(SetUp::Password)),
            ),
            (
                &[EmailCode],
                with_address,
                Some(Next::Show(Show::EmailCode)),
            ),
        ] {
            let rules = row(methods, false).rules;
            assert_eq!(has.next_for(&rules, &method), next, "{methods:?} {has:?}");
            // They may not get what is sent there, so their admin hears that they are kept out.
            let is_kept_out = next.is_none() && !rules.take_nothing_own();
            let is_kept_out = is_kept_out || next == address;
            assert_eq!(
                has.is_kept_out_by(&rules),
                is_kept_out,
                "{methods:?} {has:?}"
            );
        }
    }

    #[test]
    fn exactly_what_a_stricter_organization_wants_is_offered() {
        use Method::*;
        let passkey = Has {
            passkeys: 1,
            address: true,
            gets_codes: true,
            ..Has::default()
        };
        let with_step = Has {
            second_step: true,
            ..password()
        };
        let nothing = Has::default();
        let method = Missing::Method(BTreeSet::new());
        for (methods, second_step, has, missing, next) in [
            // A password where a passkey is asked for, and the reverse.
            (
                &[Passkey][..],
                false,
                password(),
                &method,
                Some(Next::SetUp(SetUp::Passkey)),
            ),
            (
                &[Password],
                false,
                passkey,
                &method,
                Some(Next::SetUp(SetUp::Password)),
            ),
            (
                &[Password],
                true,
                password(),
                &Missing::SecondStep,
                Some(Next::SetUp(SetUp::SecondStep)),
            ),
            (
                &[Password],
                true,
                with_step,
                &Missing::SecondStep,
                Some(Next::Show(Show::SecondStep)),
            ),
            (
                &[Password],
                true,
                with_step,
                &method,
                Some(Next::Show(Show::Password)),
            ),
            (
                &[Passkey, Password],
                true,
                passkey,
                &method,
                Some(Next::Show(Show::Passkey)),
            ),
            (
                &[EmailCode],
                false,
                passkey,
                &method,
                Some(Next::Show(Show::EmailCode)),
            ),
            // Only an admin can help these.
            (&[OutsideLogin], false, with_step, &method, None),
            (&[Password], false, nothing, &method, None),
            (&[EmailCode], false, nothing, &method, None),
        ] {
            let rules = row(methods, second_step).rules;
            let found = has.next_for(&rules, missing);
            assert_eq!(found, next, "{rules:?} {has:?} {missing:?}");
        }
        assert_eq!(passkey.next_for(&Rules::unreadable(), &method), None);
        let mailed = row(&[EmailCode], false).rules;
        let unsent = Has {
            gets_codes: false,
            ..passkey
        };
        assert_eq!(unsent.next_for(&mailed, &method), None);
    }

    /// Whoever belongs to two is asked for what the one still wants, and not again for the other, which
    /// has what it wants already.
    #[test]
    fn nobody_is_asked_for_what_an_organization_has_already() {
        use Method::*;
        let has = Has {
            passkeys: 1,
            ..password()
        };
        let one = row(&[Passkey, Password], false);
        let two = row(&[EmailCode], false);
        let (typed, mailed) = (
            Proven::SignIn(SignedInBy::Password),
            Proven::SignIn(SignedInBy::EmailCode),
        );
        let next = |recent: &[Proven]| has.next_of_own(&[one.clone(), two.clone()], recent);
        assert_eq!(next(&[]), Some(Show::Passkey));
        assert_eq!(next(&[typed]), Some(Show::EmailCode));
        assert_eq!(next(&[mailed]), Some(Show::Passkey));
    }

    /// Everything that someone could show here at all.
    fn all_of(has: &Has) -> Vec<Proven> {
        let mut all = Vec::new();
        if has.passkeys > 0 {
            all.push(Proven::SignIn(SignedInBy::Passkey));
        }
        if has.password_since.is_some() && has.address {
            all.push(Proven::SignIn(SignedInBy::Password));
        }
        if has.gets_codes {
            all.push(Proven::SignIn(SignedInBy::EmailCode));
        }
        if has.second_step && !all.is_empty() {
            all.push(Proven::SecondStep(SecondStep::Totp));
        }
        all
    }

    fn a_method() -> impl Strategy<Value = Method> {
        prop_oneof![
            Just(Method::Passkey),
            Just(Method::Password),
            Just(Method::EmailCode),
            Just(Method::OutsideLogin),
            Just(Method::OutsideLoginOfApp),
        ]
    }

    proptest! {
        /// Whoever does what they are asked for next is let in after a few pages, or is told that they
        /// cannot do it alone, and then that is so. Nobody goes round in a circle.
        #[test]
        fn showing_what_is_asked_for_next_comes_to_an_end(
            organizations in proptest::collection::vec(
                (proptest::collection::btree_set(a_method(), 0..4), any::<bool>()), 0..4),
            passkeys in 0..2_usize, has_password in any::<bool>(), second_step in any::<bool>(),
            address in any::<bool>(), codes in any::<bool>(),
            begins_with in 0..4_usize,
        ) {
            let belongs_to: Vec<_> = organizations.into_iter()
                .map(|(methods, second_step)| {
                    row(&methods.into_iter().collect::<Vec<_>>(), second_step)
                })
                .collect();
            let has = Has {
                passkeys, second_step, address,
                password_since: has_password.then_some(NOW - Duration::DAY),
                recovery_codes: 0,
                gets_codes: address && codes,
                to_show: codes,
            };
            let is_in = |shown: &[Proven]| {
                let session = crate::SessionRow {
                    person_disabled_at: None, revoked_at: None, expires_at: NOW + Duration::HOUR,
                    last_seen_at: NOW, idle: Duration::ZERO, seen_in: vec![],
                    proofs: shown.iter().map(|proven| ProofRow::new(*proven, NOW)).collect(),
                };
                session.fully_signed_in(&belongs_to, &has, NOW).is_ok()
            };
            let all = all_of(&has);
            let first = all.get(begins_with).filter(|proven| matches!(proven, Proven::SignIn(_)));
            let mut shown: Vec<_> = first.copied().into_iter().collect();
            while !is_in(&shown) {
                let Some(next) = has.next_of_own(&belongs_to, &shown) else {
                    prop_assert!(!is_in(&all), "{:?} would do for {:?}", all, belongs_to);
                    break;
                };
                let next = match next {
                    Show::Passkey => Proven::SignIn(SignedInBy::Passkey),
                    Show::Password => Proven::SignIn(SignedInBy::Password),
                    Show::EmailCode => Proven::SignIn(SignedInBy::EmailCode),
                    Show::SecondStep => Proven::SecondStep(SecondStep::Totp),
                };
                prop_assert!(all.contains(&next), "they do not have {:?}", next);
                prop_assert!(!shown.contains(&next), "{:?} again", next);
                shown.push(next);
            }
        }

        /// Whatever an organization asks for, a link that goes to a mailbox does not open it alone when
        /// it asks for two, and no admin of another helps.
        #[test]
        fn no_mailbox_opens_an_organization_that_asks_for_two(
            others in proptest::collection::vec(
                (proptest::collection::btree_set(a_method(), 0..4), any::<bool>(), any::<bool>()), 0..4),
            has_step in any::<bool>(), codes in 0..3_usize,
        ) {
            let strict = row(&[Method::Passkey, Method::Password], true);
            let mut belongs_to = vec![strict.clone()];
            let mut recovery = RecoveryRow::default();
            for (methods, second_step, vouches) in others {
                let methods: Vec<_> = methods.into_iter().collect();
                let other = row(&methods, second_step);
                if vouches {
                    recovery.vouched_by.insert(other.organization);
                }
                belongs_to.push(other);
            }
            let has = Has { second_step: has_step, recovery_codes: codes, ..password() };
            prop_assert!(recovery_needs(&belongs_to, &has, &recovery).is_some());
        }
    }
}

//! Taking one step: the only place where something in an app is changed.
//!
//! Whose the account is and what is in it is read right before. What an app answers to a change is what it
//! says, so how things are is read once more right after, and only that is told. What was asked and got no
//! answer may have been done all the same: it is looked at, and never asked again from here.

use std::collections::BTreeMap;

use hallkeep_core::provisioning::{Everybody, compared};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;

use crate::matching::{Other, Whose};
use crate::reading::{self, Asked, Read, field, key};
use crate::{
    AccountId, App, AppAccount, By, Changes, Closing, Difference, ExternalIds, Fault, Field,
    Method, Person, Profile, Sends, Should, Step, Unclear, matching,
};

const USER: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
const PATCH: &str = "urn:ietf:params:scim:api:messages:2.0:PatchOp";

/// Whether the app may have done it: nothing came back that says yes or no.
fn is_open_question(fault: Fault) -> bool {
    matches!(
        fault,
        Fault::NoAnswer | Fault::TooMuch | Fault::NotScim | Fault::NotSure
    )
}

/// Whether a yes to the account as it was seen is one to the account as it is. Where our id does not say
/// whose it is, somebody in the app can have given it to another person in between.
fn is_as_seen(by: By, seen: &AppAccount, now: &AppAccount) -> bool {
    by == By::ExternalId || matching::is_same_persons(seen, now)
}

/// Whether a change that is worked out anew is the one that was said yes to. It is one to the account as it
/// was seen, with all its addresses. Whose they are is not known here.
fn is_still(step: &Step, now: &Step) -> bool {
    let mut now = now.clone();
    if let (Step::Change { strange: seen, .. }, Step::Change { strange, .. }) = (step, &mut now) {
        strange.clone_from(seen);
    }
    now == *step
}

/// What there is after a step was taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    /// The account as the app has it now, whose id the caller keeps. None is there for somebody who should
    /// have none.
    pub account: Option<AppAccount>,
    /// The account as it was right before. An address can have come into it since the step was worked out,
    /// and a report on somebody who left says that. None where there was none.
    pub before: Option<AppAccount>,
    /// Whether the app says that it made the account just now, and it has what it was sent and nothing else. An app can
    /// answer with one that was there before.
    pub is_new: bool,
}

impl App {
    /// Does what a step says for this person, if it still says that. [`Fault::Different`] means that it
    /// would be another step by now.
    ///
    /// A step that was taken before, by a program that was stopped in the middle, is taken as done.
    pub async fn take(
        &self,
        sends: &impl Sends,
        person: &Person,
        step: &Step,
        now: OffsetDateTime,
    ) -> Result<Taken, Fault> {
        match step {
            Step::Matched { account, by, .. } => {
                let there = self.read_again(sends, person, account, now).await?;
                let there = there.ok_or(Fault::Different)?.account;
                match self.step_now(person, &there) {
                    Step::Matched {
                        account: is,
                        by: now,
                        ..
                    } if now == *by && is_as_seen(now, account, &is) => Ok(Taken {
                        account: Some(is),
                        before: Some(there),
                        is_new: false,
                    }),
                    _ => Err(Fault::Different),
                }
            }
            Step::Nothing | Step::NotTheirs(_) => Ok(Taken {
                account: None,
                before: None,
                is_new: false,
            }),
            Step::Unclear(Unclear::LeftOut | Unclear::NoLongerFits(_)) => Err(Fault::NotSure),
            Step::Unclear(_) => Err(Fault::Unclear),
            Step::Make(profile) => {
                let (account, is_new) = self.make(sends, person, profile, now).await?;
                Ok(Taken {
                    account: Some(account),
                    before: None,
                    is_new,
                })
            }
            Step::Change { account, .. } => self.change(sends, person, step, account, now).await,
            Step::Close { account, .. } => Ok(Taken {
                account: None,
                before: self.close(sends, person, step, account, now).await?,
                is_new: false,
            }),
        }
    }

    /// Takes over an account that has an id from somewhere else ([`Unclear::AnotherId`]): our id takes the
    /// place of the other one, and the rest is made to fit. Only a person's yes to this account for this
    /// person allows it, and nothing here calls it by itself. `seen` is the account as they saw it. When
    /// anything about it is different by now, it is [`Fault::Different`].
    ///
    /// When the id in it is ours for somebody else who works here, or the account is just as much theirs, nothing is
    /// sent. Whoever has left is not asked about: their id gives way. Nothing is sent either for a person who has an
    /// account with our id already.
    ///
    /// An app that keeps an id as it was made keeps the other one. There the caller keeps the yes, which is
    /// [`Person::after_a_yes_to`] the account as it was seen, and the account counts as theirs by that.
    pub async fn take_over(
        &self,
        sends: &impl Sends,
        person: &Person,
        seen: &AppAccount,
        everybody: &Everybody,
        now: OffsetDateTime,
    ) -> Result<AppAccount, Fault> {
        let Should::Have(profile) = &person.should else {
            return Err(Fault::Different);
        };
        // No id in such an app says whose an account is, so none is in the way.
        if self.ways().external_ids == ExternalIds::NotKept {
            return Err(Fault::Unclear);
        }
        let asked = Step::Unclear(Unclear::AnotherId(seen.clone()));
        let account = std::slice::from_ref(seen);
        let mut others = matching::others(everybody, std::slice::from_ref(person), account);
        others.retain(Other::is_here);
        if self.step_among(person, &others, account) != asked {
            return Err(Fault::Different);
        }
        if self.ways().external_ids == ExternalIds::KeptAsMade {
            return self.take_as_it_is(sends, person, seen, now).await;
        }
        match self.look_up_alone(sends, person, now).await? {
            Step::Unclear(Unclear::AnotherId(there)) if there == *seen => {}
            // Done before, when nobody was there any more to hear of it.
            Step::Matched { account, by, .. } | Step::Change { account, by, .. }
                if by == By::ExternalId
                    && account.id == seen.id
                    && !matching::has_new_address(person, seen, &account) =>
            {
                return Ok(account);
            }
            _ => return Err(Fault::Different),
        }
        let there = self.read_again(sends, person, seen, now).await?;
        let there = there.filter(|there| there.account == *seen);
        let there = there.ok_or(Fault::Different)?;
        let differences = matching::differences(person, profile, &there.account, self.ways());
        let changed = changed(&differences, profile, &there.raw);
        let written = self.write(sends, &seen.id, there, changed, now).await;
        let (after, fault) = self.after(sends, person, seen, written, now).await?;
        let after = after.ok_or(Fault::Different)?;
        if matching::whose(person, &after, self.ways()) == Whose::Theirs(By::ExternalId) {
            return Ok(after);
        }
        Err(fault.unwrap_or(Fault::NotSure))
    }

    /// The same for an account that was known as somebody else's here until now, and that is this person's by a yes which
    /// named both. Whoever had it is not to be among `everybody`.
    ///
    /// Where the app says by no id whose the account is, it is theirs by the yes alone, which the caller keeps.
    pub async fn hand_over(
        &self,
        sends: &impl Sends,
        person: &Person,
        seen: &AppAccount,
        everybody: &Everybody,
        now: OffsetDateTime,
    ) -> Result<AppAccount, Fault> {
        let step = self.look_up(sends, person, everybody, now).await?;
        if let Step::Unclear(Unclear::AnotherId(_)) = step {
            return self.take_over(sends, person, seen, everybody, now).await;
        }
        let there = step.account().ok_or(Fault::Different)?;
        // Done before, when nobody was there any more to hear of it.
        let is_done = matches!(step, Step::Matched { .. })
            && there.id == seen.id
            && !matching::has_new_address(person, seen, there);
        if person.should == Should::HaveNone || there != seen && !is_done {
            return Err(Fault::Different);
        }
        let taken = self.take(sends, person, &step, now).await?;
        taken.account.ok_or(Fault::Different)
    }

    /// The same where our id cannot take the place of the other one: by the yes alone.
    async fn take_as_it_is(
        &self,
        sends: &impl Sends,
        person: &Person,
        seen: &AppAccount,
        now: OffsetDateTime,
    ) -> Result<AppAccount, Fault> {
        let person = &person.after_a_yes_to(seen);
        let step = self.look_up_alone(sends, person, now).await?;
        let there = step.account().ok_or(Fault::Different)?;
        // Done before, when nobody was there any more to hear of it.
        let is_done = matches!(step, Step::Matched { .. })
            && there.id == seen.id
            && !matching::has_new_address(person, seen, there);
        if there != seen && !is_done {
            return Err(Fault::Different);
        }
        let taken = self.take(sends, person, &step, now).await?;
        taken.account.ok_or(Fault::Different)
    }

    async fn make(
        &self,
        sends: &impl Sends,
        person: &Person,
        profile: &Profile,
        now: OffsetDateTime,
    ) -> Result<(AppAccount, bool), Fault> {
        if person.should != Should::Have(profile.clone()) {
            return Err(Fault::Different);
        }
        match self.look_up_alone(sends, person, now).await? {
            Step::Make(_) => {}
            // Made before, when nobody was there any more to hear of it.
            Step::Matched { account, by, .. } | Step::Change { account, by, .. }
                if by == By::ExternalId && account.is_open =>
            {
                return Ok((account, false));
            }
            Step::Unclear(Unclear::LeftOut) => return Err(Fault::NotSure),
            _ => return Err(Fault::Different),
        }
        let body = self.new_account(person, profile).to_string();
        let address = self.users_address()?;
        let made = self
            .ask(sends, Method::Post, address, Some(body), Asked::Write, now)
            .await;
        // An app can answer with an account that was there before, so what it names is where to look.
        let mut named = person.clone();
        let mut is_new = false;
        let mut fault = None;
        match made {
            Ok(answer) => {
                is_new = answer.status == 201;
                let read = reading::one(&answer.body, self.token()).ok();
                named.account = read.map(|read| read.account.id);
            }
            Err(why) if is_open_question(why) || why == Fault::AddressTaken => fault = Some(why),
            Err(why) => return Err(why),
        }
        // When this gets no answer either, the next try begins by looking.
        let or_first = |why| fault.unwrap_or(why);
        // What was read before cannot say what came of it.
        let step = self.without_list().look_up_alone(sends, &named, now).await;
        match step.map_err(or_first)? {
            Step::Matched { account, by, .. } | Step::Change { account, by, .. }
                if self.is_made(&named, &account, by, is_new) =>
            {
                // By its id, where it was found in another way.
                let there = self.read_again(sends, &named, &account, now).await;
                let there = there.map_err(or_first)?.ok_or(Fault::NotSure)?.account;
                let is_theirs = matching::whose(&named, &there, self.ways()) == Whose::Theirs(by);
                if is_theirs && there.is_open {
                    let is_as_sent = self.is_as_sent(&named, profile, &there);
                    Ok((there, is_new && is_as_sent))
                } else {
                    Err(Fault::NotSure)
                }
            }
            Step::Make(_) | Step::Unclear(Unclear::LeftOut) => Err(fault.unwrap_or(Fault::NotSure)),
            // One with their address is there, and nothing says that it is the new one.
            _ => Err(Fault::Different),
        }
    }

    /// Whether an account has what was sent to have it made, and no other address.
    fn is_as_sent(&self, named: &Person, profile: &Profile, there: &AppAccount) -> bool {
        let ways = self.ways();
        let own = [compared(&profile.address), compared(profile.called())];
        matching::differences(named, profile, there, ways).is_empty()
            && there
                .leads_from()
                .into_iter()
                .all(|one| own.contains(&Some(one)))
    }

    /// Whether an account that is there after one was made is the new one: it has our id. An app that keeps
    /// none has to say that it made one, name it, and have their address in it.
    fn is_made(&self, named: &Person, account: &AppAccount, by: By, is_new: bool) -> bool {
        match by {
            By::ExternalId => true,
            By::Account if self.ways().external_ids != ExternalIds::NotKept => false,
            By::Account => is_new && matching::has_their_address(named, account, self.ways()),
            By::Address => false,
        }
    }

    async fn change(
        &self,
        sends: &impl Sends,
        person: &Person,
        step: &Step,
        seen: &AppAccount,
        now: OffsetDateTime,
    ) -> Result<Taken, Fault> {
        let Should::Have(profile) = &person.should else {
            return Err(Fault::Different);
        };
        let Step::Change { differences, .. } = step else {
            return Err(Fault::Different);
        };
        let there = self.read_again(sends, person, seen, now).await?;
        let there = there.ok_or(Fault::Different)?;
        let before = there.account.clone();
        let done = |account| {
            Ok(Taken {
                account: Some(account),
                before: Some(before.clone()),
                is_new: false,
            })
        };
        match self.step_now(person, &there.account) {
            // Done before, when nobody was there any more to hear of it.
            Step::Matched { account, .. } if !matching::has_new_address(person, seen, &account) => {
                return done(account);
            }
            now if is_still(step, &now) => {}
            _ => return Err(Fault::Different),
        }
        let changed = changed(differences, profile, &there.raw);
        let written = self.write(sends, &seen.id, there, changed, now).await;
        let (after, fault) = self.after(sends, person, seen, written, now).await?;
        let after = after.ok_or(Fault::Different)?;
        let has_new = matching::has_new_address(person, seen, &after);
        match (self.step_now(person, &after), fault) {
            // It was to be opened again, and the app did not.
            (Step::Change { account, .. }, None) if !account.is_open => Err(Fault::NotSure),
            // Another address came into it, and nothing in it says that it is theirs. The caller would keep
            // its id.
            (Step::Matched { by, .. } | Step::Change { by, .. }, _)
                if by != By::ExternalId && has_new =>
            {
                Err(Fault::Different)
            }
            (Step::Matched { account, .. }, _) | (Step::Change { account, .. }, None) => {
                done(account)
            }
            (Step::Change { .. }, Some(fault)) => Err(fault),
            _ => Err(Fault::Different),
        }
    }

    async fn close(
        &self,
        sends: &impl Sends,
        person: &Person,
        step: &Step,
        seen: &AppAccount,
        now: OffsetDateTime,
    ) -> Result<Option<AppAccount>, Fault> {
        // A yes to closing is none to deleting.
        let is_agreed = matches!(step, Step::Close { how, .. } if *how == self.closing());
        if person.should != Should::HaveNone || !is_agreed {
            return Err(Fault::Different);
        }
        let Some(there) = self.read_again(sends, person, seen, now).await? else {
            return Ok(None);
        };
        let before = there.account.clone();
        // What is deleted does not come back, so it is the very account that was seen, whoever said yes to it.
        if self.closing() == Closing::Delete && before != *seen {
            return Err(Fault::Different);
        }
        let is_to_go =
            self.closing() == Closing::Delete && person.turned_off.as_ref() == Some(&seen.id);
        if !before.is_open && !is_to_go {
            return Ok(Some(before));
        }
        // Whose it is has to be the same. What else changed about it is no reason to leave it open.
        let is_theirs = match self.step_now(person, &there.account) {
            Step::Close { by, .. } => {
                is_as_seen(by, seen, &there.account)
                    && there.account.external_id == seen.external_id
            }
            _ => false,
        };
        if !is_theirs {
            return Err(Fault::Different);
        }
        let written = match self.closing() {
            Closing::Deactivate => {
                let closed = vec![(vec!["active"], Value::Bool(false))];
                self.write(sends, &seen.id, there, closed, now).await
            }
            Closing::Delete => self.delete(sends, &seen.id, now).await,
        };
        let (after, fault) = self.after(sends, person, seen, written, now).await?;
        match after {
            // An app that says yes and does nothing leaves somebody in who should be out.
            Some(after) if after.is_open => {
                let fault = fault.filter(|fault| *fault != Fault::NotSure);
                Err(fault.unwrap_or(Fault::StillOpen))
            }
            // It was closed before, so that it is says nothing of what the app did.
            Some(_) if is_to_go && let Some(fault) = fault => Err(fault),
            _ => Ok(Some(before)),
        }
    }

    /// The step for this person if this is the account that leads to them.
    fn step_now(&self, person: &Person, account: &AppAccount) -> Step {
        self.step_for(person, std::slice::from_ref(account))
    }

    /// How the account is after something was written, and the fault there was. It is read, whatever the app
    /// answered.
    async fn after(
        &self,
        sends: &impl Sends,
        person: &Person,
        seen: &AppAccount,
        written: Result<(), Fault>,
        now: OffsetDateTime,
    ) -> Result<(Option<AppAccount>, Option<Fault>), Fault> {
        let fault = match written {
            Ok(()) => None,
            Err(fault) if is_open_question(fault) => Some(fault),
            Err(fault) => return Err(fault),
        };
        // When this gets no answer either, the next try begins by looking.
        let after = self.read_again(sends, person, seen, now).await;
        let after = after.map_err(|why| fault.unwrap_or(why))?;
        Ok((after.map(|read| read.account), fault))
    }

    /// Changes an account.
    async fn write(
        &self,
        sends: &impl Sends,
        id: &AccountId,
        there: Read,
        changed: Changed,
        now: OffsetDateTime,
    ) -> Result<(), Fault> {
        let (method, body) = match self.ways().changes {
            Changes::Patch => {
                let one = |(path, value): (Vec<&str>, Value)| json!({ "op": "replace", "path": path.join("."), "value": value });
                let operations: Vec<_> = changed.into_iter().map(one).collect();
                (Method::Patch, patch(operations).to_string())
            }
            Changes::PatchTogether => {
                let mut value = Map::new();
                // Some apps put the name in the place of the whole one.
                if let Some(name) = field(&there.raw, "name").filter(|name| name.is_object())
                    && changed
                        .iter()
                        .any(|(path, _)| path.first() == Some(&"name"))
                {
                    value.insert("name".to_owned(), name.clone());
                }
                for (path, one) in changed {
                    set(&mut value, &path, one);
                }
                let operation = json!({ "op": "replace", "value": value });
                (Method::Patch, patch(vec![operation]).to_string())
            }
            Changes::Put => {
                let before = Value::Object(there.raw.clone());
                let mut after = there.raw;
                for (path, value) in changed {
                    set(&mut after, &path, value);
                }
                let after = Value::Object(after);
                (Method::Put, as_it_came(&there.text, &before, &after))
            }
        };
        let address = self.account_address(id)?;
        self.ask(sends, method, address, Some(body), Asked::Write, now)
            .await?;
        Ok(())
    }

    async fn delete(
        &self,
        sends: &impl Sends,
        id: &AccountId,
        now: OffsetDateTime,
    ) -> Result<(), Fault> {
        let address = self.account_address(id)?;
        let answer = self.send(sends, Method::Delete, address, None).await?;
        match reading::fault(&answer, Asked::Delete, now) {
            Some(_) if reading::is_not_there(&answer) => Ok(()),
            // Something on the way says so, or an app in words of its own.
            Some(_) if matches!(answer.status, 404 | 410) => Err(Fault::NotSure),
            Some(fault) => Err(fault),
            None => Ok(()),
        }
    }

    fn new_account(&self, person: &Person, profile: &Profile) -> Value {
        let mut name = Map::from_iter([("formatted".to_owned(), json!(profile.name))]);
        let (given, family) = profile.in_two();
        for (part, own) in [("givenName", given), ("familyName", family)] {
            if let Some(own) = own.filter(|own| !own.is_empty()) {
                name.insert(part.to_owned(), json!(own));
            }
        }
        json!({
            "schemas": [USER],
            "externalId": person.id.as_uuid().to_string(),
            "userName": profile.called(),
            "name": name,
            "displayName": profile.name,
            "emails": [work(&profile.address)],
            "active": true,
        })
    }
}

/// What to set, and where: the name of an attribute, and of one inside it.
type Changed = Vec<(Vec<&'static str>, Value)>;

fn changed(differences: &[Difference], profile: &Profile, raw: &Map<String, Value>) -> Changed {
    let mut changed = Vec::new();
    for difference in differences {
        let to = json!(difference.to);
        match difference.field {
            Field::ExternalId => changed.push((vec!["externalId"], to)),
            Field::UserName => changed.push((vec!["userName"], to)),
            Field::Address => changed.push((vec!["emails"], emails(raw, &profile.address))),
            Field::Name => {
                let name = field(raw, "name").and_then(Value::as_object);
                if name.is_some_and(|name| field(name, "formatted").is_some()) {
                    changed.push((vec!["name", "formatted"], to.clone()));
                }
                changed.push((vec!["displayName"], to));
            }
            Field::GivenName => changed.push((vec!["name", "givenName"], to)),
            Field::FamilyName => changed.push((vec!["name", "familyName"], to)),
            Field::Active => changed.push((vec!["active"], Value::Bool(true))),
        }
    }
    changed
}

fn work(address: &str) -> Value {
    json!({ "value": address, "type": "work", "primary": true })
}

/// All addresses of an account, with this one as the main one. It takes the place of the main one before
/// it, unless it was there already, and the others stay as they are.
fn emails(raw: &Map<String, Value>, address: &str) -> Value {
    let mut others: Vec<Value> = Vec::new();
    let mut main = None;
    let mut first = None;
    let mut own = None;
    for entry in reading::entries(raw) {
        let mut entry = match entry {
            Value::Object(entry) => entry.clone(),
            Value::String(value) => Map::from_iter([("value".to_owned(), json!(value))]),
            _ => continue,
        };
        let says_main = field(&entry, "primary").and_then(reading::truth) == Some(true);
        // One without an address is none that could be replaced.
        let says_address = reading::address(&Value::Object(entry.clone())).is_some();
        set(&mut entry, &["primary"], Value::Bool(false));
        let value = field(&entry, "value").and_then(Value::as_str);
        if value.and_then(compared) == compared(address) {
            own = Some(entry);
        } else {
            if says_address && says_main && main.is_none() {
                main = Some(others.len());
            }
            if says_address && first.is_none() {
                first = Some(others.len());
            }
            others.push(Value::Object(entry));
        }
    }
    let new = match own {
        Some(mut own) => {
            set(&mut own, &["primary"], Value::Bool(true));
            Value::Object(own)
        }
        None => {
            // The main one is the first where none says that it is.
            if let Some(before) = main.or(first) {
                others.remove(before);
            }
            work(address)
        }
    };
    others.insert(0, new);
    Value::Array(others)
}

/// What an app gets back of what it sent, with the changes: what is the same goes back letter by letter,
/// since we do not understand all of it.
fn as_it_came(text: &RawValue, before: &Value, after: &Value) -> String {
    if before == after {
        return text.get().to_owned();
    }
    let texts = serde_json::from_str::<BTreeMap<String, &RawValue>>(text.get());
    let (Value::Object(before), Value::Object(after), Ok(texts)) = (before, after, texts) else {
        return after.to_string();
    };
    let parts = after.iter().map(|(name, after)| {
        let there = texts.get(name).zip(before.get(name));
        let value = match there {
            Some((text, before)) => as_it_came(text, before, after),
            None => after.to_string(),
        };
        format!("{}:{value}", Value::from(name.as_str()))
    });
    format!("{{{}}}", parts.collect::<Vec<_>>().join(","))
}

fn patch(operations: Vec<Value>) -> Value {
    json!({ "schemas": [PATCH], "Operations": operations })
}

/// Sets an attribute under the name that the object has for it already.
fn set(object: &mut Map<String, Value>, path: &[&str], value: Value) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    let name = key(object, first).to_owned();
    if rest.is_empty() {
        object.insert(name, value);
        return;
    }
    let inner = object.entry(name).or_insert_with(|| json!({}));
    if !inner.is_object() {
        *inner = json!({});
    }
    if let Value::Object(inner) = inner {
        set(inner, rest, value);
    }
}

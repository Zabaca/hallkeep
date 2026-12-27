//! Taking one step: the only place where something in an app is changed.
//!
//! What the step is about is read right before. What was asked and got no answer may have been done all the
//! same, so it is looked at, and never asked again from here.

use serde_json::{Map, Value, json};
use time::OffsetDateTime;

use crate::reading::{self, Asked, Read, field, key};
use crate::{
    AccountId, App, AppAccount, By, Changes, Closing, Difference, ExternalIds, Fault, Field,
    Method, Person, Profile, Sends, Should, Step, matching,
};

const USER: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
const PATCH: &str = "urn:ietf:params:scim:api:messages:2.0:PatchOp";

/// Whether the app may have done it: nothing came back that says yes or no.
fn is_open_question(fault: Fault) -> bool {
    matches!(fault, Fault::NoAnswer | Fault::TooMuch | Fault::NotScim)
}

impl App {
    /// Does what a step says for this person, if it still says that. [`Fault::Different`] means that it
    /// would be another step by now.
    ///
    /// It gives back the account as the app has it afterwards, whose id the caller keeps. None is there for
    /// somebody who should have none. A step that was taken before, by a program that was stopped in the
    /// middle, is taken as done.
    pub async fn take(
        &self,
        sends: &impl Sends,
        person: &Person,
        step: &Step,
        now: OffsetDateTime,
    ) -> Result<Option<AppAccount>, Fault> {
        match step {
            Step::Matched { account, .. } => Ok(Some(account.clone())),
            Step::Nothing | Step::Unclear(_) => Ok(None),
            Step::Make(profile) => self.make(sends, person, profile, now).await.map(Some),
            Step::Change { account, .. } => self
                .change(sends, person, step, &account.id, now)
                .await
                .map(Some),
            Step::Close { account, .. } => {
                self.close(sends, person, account, now).await.map(|()| None)
            }
        }
    }

    async fn make(
        &self,
        sends: &impl Sends,
        person: &Person,
        profile: &Profile,
        now: OffsetDateTime,
    ) -> Result<AppAccount, Fault> {
        if person.should != Should::Have(profile.clone()) {
            return Err(Fault::Different);
        }
        match self.look_up(sends, person, now).await? {
            Step::Make(_) => {}
            // Made before, when nobody was there any more to hear of it.
            Step::Matched { account, by } | Step::Change { account, by, .. }
                if by != By::Address && account.is_open =>
            {
                return Ok(account);
            }
            _ => return Err(Fault::Different),
        }
        let body = self.new_account(person, profile).to_string();
        let address = self.users_address()?;
        let made = self
            .ask(sends, Method::Post, address, Some(body), Asked::Write, now)
            .await
            .and_then(|answer| reading::one(&answer.body, self.token()));
        let fault = match made {
            Ok(read) if self.can_be_theirs(person, &read.account) => return Ok(read.account),
            // Its id would be kept as this person's, and the account closed when they leave.
            Ok(_) => Fault::NotScim,
            Err(fault) if is_open_question(fault) || fault == Fault::AddressTaken => fault,
            Err(fault) => return Err(fault),
        };
        // When this gets no answer either, the next try begins by looking.
        match self.look_up(sends, person, now).await.map_err(|_| fault)? {
            Step::Matched { account, by } | Step::Change { account, by, .. }
                if by != By::Address && account.is_open =>
            {
                Ok(account)
            }
            // It was not there right before, and it is in everything as it was sent.
            Step::Matched { account, .. } if fault != Fault::AddressTaken => Ok(account),
            Step::Make(_) => Err(fault),
            _ => Err(Fault::Different),
        }
    }

    async fn change(
        &self,
        sends: &impl Sends,
        person: &Person,
        step: &Step,
        id: &AccountId,
        now: OffsetDateTime,
    ) -> Result<AppAccount, Fault> {
        let Should::Have(profile) = &person.should else {
            return Err(Fault::Different);
        };
        let there = self.read_one(sends, id, now).await?;
        let there = there.ok_or(Fault::Different)?;
        match self.step_now(person, &there.account) {
            Step::Matched { account, .. } => return Ok(account),
            now if now == *step => {}
            _ => return Err(Fault::Different),
        }
        let Step::Change { differences, .. } = step else {
            return Err(Fault::Different);
        };
        let changed = changed(differences, profile, &there.raw);
        let written = self.write(sends, id, there, changed, now).await;
        let (after, fault) = self.after(sends, id, written, now).await?;
        let after = after.ok_or(Fault::Different)?.account;
        let is_done = || matches!(self.step_now(person, &after), Step::Matched { .. });
        match fault {
            Some(fault) if !is_done() => Err(fault),
            _ => Ok(after),
        }
    }

    async fn close(
        &self,
        sends: &impl Sends,
        person: &Person,
        seen: &AppAccount,
        now: OffsetDateTime,
    ) -> Result<(), Fault> {
        if person.should != Should::HaveNone {
            return Err(Fault::Different);
        }
        let Some(there) = self.read_one(sends, &seen.id, now).await? else {
            return Ok(());
        };
        if !there.account.is_open {
            return Ok(());
        }
        // Whose it is has to be the same. What else changed about it is no reason to leave it open.
        let is_theirs = matches!(self.step_now(person, &there.account), Step::Close { .. });
        if !is_theirs || there.account.external_id != seen.external_id {
            return Err(Fault::Different);
        }
        let written = match self.closing() {
            Closing::Deactivate => {
                let closed = vec![(vec!["active"], Value::Bool(false))];
                self.write(sends, &seen.id, there, closed, now).await
            }
            Closing::Delete => self.delete(sends, &seen.id, now).await,
        };
        // An answer can say less than there is. That it is still open is believed only when it is read.
        let written = written.map(|read| read.filter(|read| !read.account.is_open));
        let (after, fault) = self.after(sends, &seen.id, written, now).await?;
        match after {
            // An app that says yes and does nothing leaves somebody in who should be out.
            Some(after) if after.account.is_open => Err(fault.unwrap_or(Fault::StillOpen)),
            _ => Ok(()),
        }
    }

    /// Whether an app that made an account answered with that one: it has our id or their address, and no
    /// id from somewhere else.
    fn can_be_theirs(&self, person: &Person, account: &AppAccount) -> bool {
        let step = self.step_now(person, account);
        let keeps_ours = self.ways().external_ids != ExternalIds::NotKept;
        let is_foreign = keeps_ours && step.foreign_id(person.id).is_some();
        step.account().is_some() && !is_foreign
    }

    /// The step for this person if this is their account.
    fn step_now(&self, person: &Person, account: &AppAccount) -> Step {
        let there = std::slice::from_ref(account);
        let (steps, _) = matching::steps(std::slice::from_ref(person), there, self.ways());
        let step = steps.into_iter().next().map(|(_, step)| step);
        step.unwrap_or(Step::Nothing)
    }

    /// How the account is after something was written, and the fault there was. It is read again unless the
    /// answer said how it is.
    async fn after(
        &self,
        sends: &impl Sends,
        id: &AccountId,
        written: Result<Option<Read>, Fault>,
        now: OffsetDateTime,
    ) -> Result<(Option<Read>, Option<Fault>), Fault> {
        match written {
            Ok(Some(read)) => Ok((Some(read), None)),
            Ok(None) => Ok((self.read_one(sends, id, now).await?, None)),
            Err(fault) if is_open_question(fault) => {
                // When this gets no answer either, the next try begins by looking.
                let after = self.read_one(sends, id, now).await;
                Ok((after.map_err(|_| fault)?, Some(fault)))
            }
            Err(fault) => Err(fault),
        }
    }

    /// Changes an account. Gives back how it is now where the answer says so.
    async fn write(
        &self,
        sends: &impl Sends,
        id: &AccountId,
        there: Read,
        changed: Changed,
        now: OffsetDateTime,
    ) -> Result<Option<Read>, Fault> {
        let (method, body) = match self.ways().changes {
            Changes::Patch => {
                let one = |(path, value): (Vec<&str>, Value)| json!({ "op": "replace", "path": path.join("."), "value": value });
                let operations: Vec<_> = changed.into_iter().map(one).collect();
                (Method::Patch, patch(operations))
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
                (Method::Patch, patch(vec![operation]))
            }
            Changes::Put => {
                let mut raw = there.raw;
                for (path, value) in changed {
                    set(&mut raw, &path, value);
                }
                (Method::Put, Value::Object(raw))
            }
        };
        let address = self.account_address(id)?;
        let answer = self
            .ask(
                sends,
                method,
                address,
                Some(body.to_string()),
                Asked::Write,
                now,
            )
            .await?;
        let read = reading::one(&answer.body, self.token()).ok();
        Ok(read.filter(|read| read.account.id == *id))
    }

    async fn delete(
        &self,
        sends: &impl Sends,
        id: &AccountId,
        now: OffsetDateTime,
    ) -> Result<Option<Read>, Fault> {
        let address = self.account_address(id)?;
        let answer = self.send(sends, Method::Delete, address, None).await?;
        match reading::fault(&answer, Asked::Delete, now) {
            Some(fault) if !matches!(answer.status, 404 | 410) => Err(fault),
            _ => Ok(None),
        }
    }

    fn new_account(&self, person: &Person, profile: &Profile) -> Value {
        let mut name = Map::from_iter([("formatted".to_owned(), json!(profile.name))]);
        let (given, family) = profile.in_two(self.ways().names);
        for (part, own) in [("givenName", given), ("familyName", family)] {
            if let Some(own) = own.filter(|own| !own.is_empty()) {
                name.insert(part.to_owned(), json!(own));
            }
        }
        json!({
            "schemas": [USER],
            "externalId": person.id.as_uuid().to_string(),
            "userName": profile.address,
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
    let mut own = None;
    for entry in reading::entries(raw) {
        let mut entry = match entry {
            Value::Object(entry) => entry.clone(),
            Value::String(value) => Map::from_iter([("value".to_owned(), json!(value))]),
            _ => continue,
        };
        let is_main = field(&entry, "primary").and_then(reading::truth) == Some(true);
        set(&mut entry, &["primary"], Value::Bool(false));
        let value = field(&entry, "value").and_then(Value::as_str);
        if value.and_then(matching::compared) == matching::compared(address) {
            own = Some(entry);
        } else if is_main && main.is_none() {
            main = Some(others.len());
            others.push(Value::Object(entry));
        } else {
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
            let before = main.unwrap_or(0);
            if before < others.len() {
                others.remove(before);
            }
            work(address)
        }
    };
    others.insert(0, new);
    Value::Array(others)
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

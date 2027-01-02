//! Bringing those whom an owner said yes to (ticket 36d-2). All is read anew, and each person is held against what
//! the owner read of them. One comes after the other, each in a change of their own, so whatever breaks it off
//! leaves everybody whole or not here, and the same command goes on. No record is kept of how far it is: who is
//! here says it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use hallkeep_authentik::{DigitsKey, Password, Reading};
use hallkeep_cli::{Exit, PeopleToBring, Problem, Source, no_file, write_the_rest};
use hallkeep_core::{
    Beside, Brought, CameBefore, Comes, ComesIn, ComesPassword, HereAlready, KeptId, LoginHere,
    Meets, Mention, MoveId, MoveList, MoveRefused, OrganizationId, PasswordHeld, PersonComes,
    PersonId, WhyLoginStays,
};
use hallkeep_keys::{KeyRing, Place, RingWarning};
use hallkeep_store::Store;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::ids::{self, Ids};
use super::{at_the_machine, held_against_those_here, many, not_opened, reminder, stored, written};
use crate::config::DatabaseSetting;
use crate::keys::Opened;

/// Somebody who was left out, or who came without a password.
pub struct Named {
    name: String,
    login: String,
    address: String,
    code: &'static str,
    why: String,
    fix: String,
}

impl Named {
    pub fn of(person: &PersonComes, code: &'static str, why: String, fix: String) -> Self {
        Self {
            name: person.name.clone(),
            login: person.login.clone(),
            address: person.address.clone(),
            code,
            why,
            fix,
        }
    }

    pub fn refused(person: &PersonComes, why: MoveRefused) -> Self {
        let (says, fix) = Self::why_of(why);
        Self::of(person, why.code(), says, fix)
    }

    /// What to do about somebody who opened an app that may be another than the one there.
    pub fn of_perhaps_another(&mut self) {
        let told = [MoveRefused::OpenedAlready, MoveRefused::HasAnother];
        if told.iter().any(|why| why.code() == self.code) {
            self.fix = ids::SETTLE_FIRST.to_owned();
        }
    }

    /// What is so, and what to do.
    pub fn why_of(why: MoveRefused) -> (String, String) {
        let said = why.to_string();
        match said.split_once(". ") {
            Some((why, fix)) => (format!("{why}."), fix.to_owned()),
            None => (said, String::new()),
        }
    }

    fn keeps_login(person: &PersonComes, here: &LoginHere, why: MoveRefused) -> Self {
        let (says, mut fix) = match why {
            MoveRefused::OtherLogin => (
                "That is not as the owner read it, so nothing was changed.".to_owned(),
                "Have an owner read the list again: their yes puts it right, unless an app was told it, or can have been."
                    .to_owned(),
            ),
            why => Self::why_of(why),
        };
        if why != MoveRefused::NameTold {
            fix += " Until then, do not switch an app that is told one.";
        }
        let why = format!(
            "They came with the sign-in name {}, and have {} there by now. {says}",
            here.login, person.login
        );
        Self::of(person, "came_with_another_login", why, fix)
    }

    fn wrote_login(person: &PersonComes) -> Self {
        Self::of(
            person,
            "wrote_sign_in_name",
            format!("An app that is told one is told {}.", person.login),
            "Look whether it is their own before you switch such an app. If it is somebody else's, have it changed in authentik, and have an owner read the list again.".to_owned(),
        )
    }

    fn who_came_before(one: &CameBefore) -> Self {
        let kept = &one.login_here;
        let (code, why, fix) = match &one.login {
            Some(_) => (
                "came_with_another_login",
                format!(
                    "They came with the sign-in name {kept}, and an app that is told one is told that."
                ),
                "If it is their own, give it to them again in authentik. If it is not, do not switch such an app. The next page can put it right, once they do not stay behind any more.",
            ),
            None => (
                "gone_there",
                format!(
                    "They came with the sign-in name {kept}, and are disabled in authentik by now or not there any more."
                ),
                "If they left, end them here too. If the name is not their own, do not switch an app that is told one.",
            ),
        };
        Self {
            name: one.name.clone(),
            login: one.login.clone().unwrap_or_else(|| kept.clone()),
            address: one.address.clone(),
            code,
            why,
            fix: fix.to_owned(),
        }
    }

    pub fn in_order(one: &Self, other: &Self) -> Ordering {
        (&one.name, &one.login).cmp(&(&other.name, &other.login))
    }

    pub fn json(&self) -> Value {
        json!({
            "name": self.name, "login": self.login, "address": self.address,
            "code": self.code, "detail": self.why,
            "fix": (!self.fix.is_empty()).then_some(&self.fix),
        })
    }
}

#[derive(Default)]
struct Done {
    new: usize,
    were_members: usize,
    came_before: usize,
    /// Those who have the sign-in name here that they have there by now, since this run.
    names_right: usize,
    left_out: Vec<Named>,
    need_a_letter: Vec<Named>,
    /// Those who wrote the sign-in name themselves that they have there and here.
    wrote_login: Vec<Named>,
    /// So many of whom nobody can say whether they did, and who are here with it.
    may_have_written: usize,
    /// The page that the owner said yes to does not name all of those.
    not_on_the_page: bool,
    /// Those who have another sign-in name there by now than the one that was kept when they came.
    other_login: Vec<Named>,
    /// Those who are disabled there or gone.
    gone: Vec<Named>,
}

impl Done {
    fn brought(&self) -> usize {
        self.new + self.were_members + self.came_before
    }
}

fn ring() -> Result<(KeyRing, Option<RingWarning>), Problem> {
    let file = std::env::var_os(KeyRing::FILE_VARIABLE).filter(|file| !file.is_empty());
    let content = std::env::var(KeyRing::VARIABLE).ok().map(Zeroizing::new);
    let content = content.as_ref().map(|content| content.as_str());
    let ring = KeyRing::load(
        file.map(PathBuf::from).as_deref(),
        content.filter(|content| !content.is_empty()),
    );
    ring.map_err(|error| at_the_machine(format!("{error} [{}]", error.code())))
}

pub async fn bring(
    id: &str,
    asked: &PeopleToBring<DatabaseSetting>,
    source: &Source,
    url: &str,
    to: &Mention<OrganizationId>,
    json: bool,
) -> Result<String, Problem> {
    let (ring, warning) = ring()?;
    let opened = Opened::open(url, ring).await;
    let opened = opened.map_err(|error| not_opened(format!("{error} [{}]", error.code())))?;
    let store = opened.store();
    let (id, agreed, until) = agreed(store, to, id).await?;
    let (_, print) = written(&agreed)?;
    if agreed.from != asked.address.trim() {
        return Err(Problem::new(
            Exit::Usage,
            "move_from_elsewhere",
            format!(
                "The owner said yes to people from {}. Nothing was done.",
                agreed.from
            ),
            "Give that address.",
        ));
    }
    if agreed.login.is_some() && !source.has_database() {
        return Err(Problem::new(
            Exit::Usage,
            "authentik_database_not_given",
            "The owner said yes to people who come with their passwords, and those are in authentik's database. Nobody was brought.",
            "Name it with --authentik-database, as before.",
        ));
    }
    let flows: Vec<_> = agreed.let_past.iter().map(|one| one.flow.clone()).collect();
    let reading = source.read(&flows).await?;
    let meets = store.who_meets(to.id, &reading.asks_about()).await;
    let mut now = reading.list(&agreed.from, &meets.map_err(stored)?, agreed.unused_days);
    now.set_came_before(store.who_came_from_there(to.id).await.map_err(stored)?);
    let kept_before = store.ids_kept(to.id).await.map_err(stored)?;
    held_against_those_here(&mut now, &reading, store, to, &kept_before).await?;
    let move_in = MoveIn {
        store,
        ring: &opened.ring(),
        to: to.id,
        by: (id, print),
        agreed: &agreed,
        now: &now,
    };
    // Whatever ends the run, nobody is left without having read which app may be another.
    let warned = |problem: Problem, now: &MoveList| {
        ids::perhaps_others(now)
            .iter()
            .fold(problem, |problem, one| problem.and(one))
    };
    let done = move_in.all(&reading).await;
    let done = done.map_err(|problem| warned(problem, &now))?;
    if done.brought() == 0 {
        let problem = Problem::new(
            Exit::Refused,
            "nobody_brought",
            format!(
                "Nobody was brought: {}.",
                many(
                    done.left_out.len(),
                    "person was left out",
                    "people were left out"
                )
            ),
            "Below is why, with what to do about each of them.",
        );
        let named = done.left_out.iter().map(Named::json).collect();
        let mut words = list("Not brought:", &done.left_out);
        for more in other_logins(&done) {
            words += &format!("\n\n{more}");
        }
        return Err(warned(problem, &now).naming("not_brought", named, words));
    }
    let files = match &asked.into {
        Some(folder) => {
            let files = files(store, &reading, to, &agreed, folder.clone()).await;
            Some(files.map_err(|problem| warned(problem, &now))?)
        }
        None => None,
    };
    // Once more, since an app can have been added while the people came.
    let held = read_again(&mut now, &reading, store, to).await;
    held.map_err(|problem| warned(problem, &now))?;
    let ids = Ids {
        store,
        to: to.id,
        by: (id, print),
        agreed: &agreed,
        other_logins: done.other_login.len() + done.gone.len(),
        wrote_logins: done.wrote_login.len(),
    };
    let tried = ids.keep(&now).await;
    // And once they are kept, since one that was added since the last look got them as well.
    let kept = read_again(&mut now, &reading, store, to).await;
    let tried = tried.map_err(|problem| {
        let came = many(done.brought(), "person is", "people are");
        let problem = problem.and(&format!("{came} here, of {}.", agreed.people.len()));
        warned(problem, &now)
    })?;
    let kept = kept.map_err(|problem| warned(problem, &now))?;
    let apps = ids.came_to(tried, &now, &kept);
    let not_read_of = not_read_of(&agreed, &now);
    let reminder = source.has_database().then(|| reminder(&reading));
    let warning = warning.map(|warning| warning.to_string());
    if json {
        let named = |all: &[Named]| all.iter().map(Named::json).collect::<Vec<_>>();
        let files = files.as_ref();
        let said = json!({
            "move": id,
            "brought": done.brought(),
            "of": agreed.people.len(),
            "new": done.new,
            "were_members": done.were_members,
            "came_before": done.came_before,
            "sign_in_names_put_right": done.names_right,
            "not_brought": named(&done.left_out),
            "need_a_letter": named(&done.need_a_letter),
            "wrote_sign_in_name_themselves": named(&done.wrote_login),
            "may_have_written_sign_in_name": done.may_have_written,
            "other_sign_in_name": named(&done.other_login),
            "gone_there": named(&done.gone),
            "not_read_of": named(&not_read_of),
            "folder": files.map(|files| files.folder.display().to_string()),
            "files": files.map(|files| &files.names),
            "files_left_as_they_were": files.map(|files| &files.others),
            "apps": apps.iter().map(|one| one.json()).collect::<Vec<_>>(),
            "expires_at": until.format(&Rfc3339).unwrap_or_default(),
            "reminder": reminder,
            "warning": warning,
        });
        return Ok(format!("{said:#}"));
    }
    let mut said = words(&done, &agreed, to);
    if !not_read_of.is_empty() {
        let title = "Not in the files, since the owner did not read that they come:";
        said.push(list(title, &not_read_of));
    }
    said.extend(files.map(|files| files.words()));
    said.extend(ids::words(&apps, until));
    said.extend(reminder);
    said.extend(warning);
    Ok(said.join("\n\n"))
}

/// The ids that are kept by now, and whether an app here may be another.
async fn read_again(
    now: &mut MoveList,
    reading: &Reading,
    store: &Store,
    to: &Mention<OrganizationId>,
) -> Result<Vec<KeptId>, Problem> {
    let kept = store.ids_kept(to.id).await.map_err(stored)?;
    held_against_those_here(now, reading, store, to, &kept).await?;
    Ok(kept)
}

/// What the owner of this move read and said yes to.
async fn agreed(
    store: &Store,
    to: &Mention<OrganizationId>,
    id: &str,
) -> Result<(MoveId, MoveList, OffsetDateTime), Problem> {
    let not_there = || {
        Problem::new(
            Exit::NotFound,
            "move_not_there",
            format!(
                "There is no such page for {}, or its day is over. Nobody was brought.",
                to.title
            ),
            "Give the id at the end of the page's address. If its day is over, make a new one with the same command without --move. Whoever was brought already stays.",
        )
    };
    let id: MoveId = id.trim().parse().map_err(|_| not_there())?;
    let kept = store.move_kept(to.id, id, OffsetDateTime::now_utc()).await;
    let kept = kept.map_err(stored)?.ok_or_else(not_there)?;
    if kept.agreed.is_none() {
        return Err(Problem::new(
            Exit::Later,
            "move_not_agreed",
            format!(
                "No owner of {} has said yes yet. Nobody was brought.",
                to.title
            ),
            "Have an owner read the page and say yes, and give the same command again.",
        ));
    }
    let changed = |_| {
        Problem::new(
            Exit::Conflict,
            "move_changed",
            "Another version of Hallkeep made the page that the owner said yes to, or what is kept of it was changed. Nobody was brought.",
            "Ask an owner anew, with the same command without --move.",
        )
    };
    let list: MoveList = serde_json::from_str(&kept.shown).map_err(|_| changed(()))?;
    if list.page != MoveList::PAGE || written(&list)?.1 != kept.print {
        return Err(changed(()));
    }
    Ok((id, list, kept.expires_at))
}

struct MoveIn<'a> {
    store: &'a Store,
    ring: &'a KeyRing,
    to: OrganizationId,
    by: (MoveId, [u8; 32]),
    agreed: &'a MoveList,
    now: &'a MoveList,
}

impl MoveIn<'_> {
    async fn all(&self, reading: &Reading) -> Result<Done, Problem> {
        let passwords = reading.passwords();
        let mut done = Done::default();
        // Before anybody new comes, who can have a name that is let go of here.
        let tried = self.put_names_right(&mut done).await?;
        let mut came = BTreeSet::new();
        for (id_there, person) in &self.agreed.people {
            let held = match self.agreed.held(self.now, id_there) {
                Ok(held) => held,
                Err(why) => {
                    let named = Named::of(person, why.code(), why.says(), why.fix().to_owned());
                    done.left_out.push(named);
                    continue;
                }
            };
            let password = match held {
                PasswordHeld::Same => passwords.get(id_there).copied(),
                PasswordHeld::None | PasswordHeld::Another => None,
            };
            let has_password = password.is_some();
            let brought = self.one(id_there, person, password).await;
            let brought = brought.map_err(|problem| {
                let came = many(done.brought(), "person was", "people were");
                problem.and(&format!(
                    "{came} brought by then, of {}, and perhaps one more. They are here whole. Give the same command again: it brings the rest, and nobody twice.",
                    self.agreed.people.len(),
                ))
            })?;
            match brought {
                Ok(Brought::New(_)) => done.new += 1,
                Ok(Brought::WasHere(_)) => done.were_members += 1,
                Ok(Brought::Again(_)) => done.came_before += 1,
                // It is so for everybody who is left.
                Err(refused @ (MoveRefused::NotAgreed | MoveRefused::Changed)) => {
                    let came = many(done.brought(), "person was", "people were");
                    let of = self.agreed.people.len();
                    let came = format!("{came} brought by then, of {of}, and stay.");
                    return Err(refused_as(refused, Exit::Conflict).and(&came));
                }
                Err(refused) => {
                    done.left_out.push(Named::refused(person, refused));
                    continue;
                }
            }
            came.insert(id_there);
            let now = self.now.people.get(id_there);
            let is_here =
                now.is_some_and(|one| matches!(one.here, HereAlready::Member | HereAlready::Came));
            if !has_password && !is_here {
                let (code, why) = match person.comes_in {
                    ComesIn::Letter(why) => ("no_password", why.says()),
                    _ => (
                        "password_changed",
                        "Their password there, or what is asked for beside it, is another than when the owner read the list.",
                    ),
                };
                done.need_a_letter
                    .push(Named::of(person, code, why.to_owned(), String::new()));
            }
        }
        if self.now.told_logins().next().is_some() {
            // Also of whoever was left out, or of whom the owner did not read: they can be here from an earlier run.
            for (id_there, person) in &self.now.people {
                if let Some(here) = &person.login_here
                    && let Some(why) = keeps_login(id_there, here, &tried)
                {
                    done.other_login.push(Named::keeps_login(person, here, why));
                } else if came.contains(id_there) || person.here != HereAlready::No {
                    let named = |list: &MoveList| {
                        list.changed.logins.contains(id_there)
                            && !list.changed.wrote_logins.contains(id_there)
                    };
                    if self.now.changed.wrote_logins.contains(id_there) {
                        done.wrote_login.push(Named::wrote_login(person));
                    } else if named(self.now) {
                        done.may_have_written += 1;
                        done.not_on_the_page |= !named(self.agreed);
                    }
                }
            }
            for one in &self.now.came_before {
                let all = match one.login {
                    Some(_) => &mut done.other_login,
                    None => &mut done.gone,
                };
                all.push(Named::who_came_before(one));
            }
        }
        for all in [
            &mut done.left_out,
            &mut done.need_a_letter,
            &mut done.wrote_login,
            &mut done.other_login,
            &mut done.gone,
        ] {
            all.sort_by(Named::in_order);
        }
        Ok(done)
    }

    /// The sign-in names of those who came with another one, where the owner read that it is put right and all is
    /// as they read it. The answer is of whom that was tried, and why somebody does not get theirs.
    async fn put_names_right(
        &self,
        done: &mut Done,
    ) -> Result<BTreeMap<String, Option<MoveRefused>>, Problem> {
        let logins = self.agreed.people.iter().filter(|(id, _)| {
            is_put_right(self.agreed, id)
                && is_put_right(self.now, id)
                && self.agreed.held(self.now, id).is_ok()
        });
        let logins = logins.map(|(id, one)| (id.clone(), one.login.clone()));
        let logins: BTreeMap<_, _> = logins.collect();
        if logins.is_empty() {
            return Ok(BTreeMap::new());
        }
        let now = OffsetDateTime::now_utc();
        let put = self
            .store
            .put_names_right(self.to, self.by, &logins, now)
            .await;
        let refused = put
            .map_err(stored)?
            .map_err(|refused| refused_as(refused, Exit::Conflict))?;
        done.names_right = logins.len() - refused.len();
        let tried = logins.into_keys().map(|id| {
            let why = refused.get(&id).copied();
            (id, why)
        });
        Ok(tried.collect())
    }

    /// The outer error ends all of it. The inner one is about this person.
    async fn one(
        &self,
        id_there: &str,
        person: &PersonComes,
        password: Option<(&Password, Option<&DigitsKey>)>,
    ) -> Result<Result<Brought, MoveRefused>, Problem> {
        let came = async || {
            let came = self.store.who_came(self.to, id_there).await;
            Ok::<_, Problem>(came.map_err(stored)?.unwrap_or_else(PersonId::new))
        };
        let as_whom = came().await?;
        let brought = self.bring_as(as_whom, id_there, person, password).await?;
        if brought != Err(MoveRefused::CameAsAnother) {
            return Ok(brought);
        }
        // The same command can run twice at once, and the other one brought them since they were looked for.
        let by_now = came().await?;
        if by_now == as_whom {
            return Ok(brought);
        }
        self.bring_as(by_now, id_there, person, password).await
    }

    async fn bring_as(
        &self,
        as_whom: PersonId,
        id_there: &str,
        person: &PersonComes,
        password: Option<(&Password, Option<&DigitsKey>)>,
    ) -> Result<Result<Brought, MoveRefused>, Problem> {
        let now = OffsetDateTime::now_utc();
        let password = match password {
            Some((password, digits)) => Some(ComesPassword {
                hash: Zeroizing::new(password.hash.show().to_owned()),
                since: password.set_at,
                unused_until: now + Duration::days(self.agreed.unused_days.into()),
                beside: match digits {
                    Some(key) => self.sealed(as_whom, key)?,
                    None => Beside::Nothing,
                },
            }),
            None => None,
        };
        let who = Comes {
            person: as_whom,
            id_there: id_there.to_owned(),
            name_there: person.login.clone(),
            name: person.name.clone(),
            address: person.address.clone(),
            password,
        };
        let brought = self.store.bring(self.to, self.by, &who, now).await;
        brought.map_err(stored)
    }

    fn sealed(&self, person: PersonId, key: &DigitsKey) -> Result<Beside, Problem> {
        let id = Uuid::now_v7();
        let sealed = self.ring.seal(&Place::second_step(person, id), key.show());
        let sealed = sealed.map_err(|error| at_the_machine(error.to_string()))?;
        Ok(Beside::Digits {
            id,
            sealed: sealed.as_bytes().to_vec(),
        })
    }
}

/// Why somebody who came with another sign-in name keeps it. None when it was put right by this run.
fn keeps_login(
    id_there: &str,
    here: &LoginHere,
    tried: &BTreeMap<String, Option<MoveRefused>>,
) -> Option<MoveRefused> {
    match &here.stays {
        Some(WhyLoginStays::Told(_)) => Some(MoveRefused::NameTold),
        Some(WhyLoginStays::Taken) => Some(MoveRefused::NameTaken),
        Some(WhyLoginStays::TheyWriteIt) => Some(MoveRefused::NameWritten),
        // Where it was not tried, the owner did not read that it is put right.
        None => tried
            .get(id_there)
            .copied()
            .unwrap_or(Some(MoveRefused::OtherLogin)),
    }
}

/// Whether by this list the sign-in name here gives way to the one there.
fn is_put_right(list: &MoveList, id_there: &str) -> bool {
    let one = list.people.get(id_there);
    let here = one.and_then(|one| one.login_here.as_ref());
    here.is_some_and(|here| here.stays.is_none())
}

struct Written {
    folder: PathBuf,
    names: Vec<String>,
    /// Those that were there with something else in them.
    others: Vec<String>,
}

impl Written {
    fn words(&self) -> String {
        let folder = hallkeep_authentik::seen(&self.folder.display().to_string());
        let mut said = format!(
            "The groups and the apps are in {folder}, with those in them who were read of and are here."
        );
        if !self.others.is_empty() {
            said += &format!(
                "\nThese were there already with something else in them, and were left as they are: {}. Name another folder to have them as they would be now.",
                self.others.join(", ")
            );
        }
        said
    }
}

/// Whoever would come by now without an owner having read it, and whoever was added there since and stays.
fn not_read_of(agreed: &MoveList, now: &MoveList) -> Vec<Named> {
    let stayed = |id: &String| {
        let mut stay = agreed.stay.iter();
        stay.any(|one| one.person.as_ref() == Some(id))
    };
    let come = now.people.iter();
    let come = come.map(|(id, one)| (id, &one.name, &one.login, Some(&one.address)));
    let stay = now.stay.iter().filter_map(|one| {
        let id = one.person.as_ref().filter(|id| !stayed(id))?;
        Some((id, &one.name, &one.login, one.address.as_ref()))
    });
    let all = come.chain(stay);
    let all = all.filter(|(id, ..)| !agreed.people.contains_key(*id));
    let mut all: Vec<_> = all
        .map(|(_, name, login, address)| Named {
            name: name.clone(),
            login: login.clone(),
            address: address.cloned().unwrap_or_default(),
            code: "not_read_of",
            why: "The owner did not read that they come.".to_owned(),
            fix: "The next page has them: ask an owner anew, with the same command without --move."
                .to_owned(),
        })
        .collect();
    all.sort_by(Named::in_order);
    all
}

/// It asks once more who is here, since a file with anybody else in it is refused. Only those are in them whom the
/// owner read of, and who came as the person that they are there: by an address alone, somebody who was added there
/// since would put the member who has it here into their groups.
async fn files(
    store: &Store,
    reading: &Reading,
    to: &Mention<OrganizationId>,
    agreed: &MoveList,
    folder: PathBuf,
) -> Result<Written, Problem> {
    let and = "Whoever was brought stays. Give the same command again to have the files.";
    let meets = store.who_meets(to.id, &reading.asks_about()).await;
    let meets = meets.map_err(|error| stored(error).and(and))?;
    let members = meets.into_iter().filter_map(|(id, meets)| match meets {
        Meets::Here {
            already: HereAlready::Waits | HereAlready::Came,
            address,
            ..
        } if agreed.people.contains_key(&id) => Some((id, address)),
        _ => None,
    });
    let members: BTreeMap<_, _> = members.collect();
    let files = reading.files(&to.name, &members);
    let files = files.map_err(|why| no_file(&why).and(and))?;
    let others = write_the_rest(&folder, &files).map_err(|problem| problem.and(and))?;
    Ok(Written {
        folder,
        names: files.all.into_iter().map(|file| file.name).collect(),
        others,
    })
}

impl Named {
    fn why_and_fix(&self) -> String {
        format!("{} {}", self.why, self.fix).trim().to_owned()
    }
}

fn words(done: &Done, agreed: &MoveList, to: &Mention<OrganizationId>) -> Vec<String> {
    let mut first = format!(
        "Brought {} of {} to {}.",
        done.brought(),
        agreed.people.len(),
        to.title
    );
    if !done.left_out.is_empty() {
        first += &format!(" {} not brought.", many(done.left_out.len(), "was", "were"));
    }
    if done.were_members > 0 {
        let were = many(done.were_members, "of them was", "of them were");
        first += &format!(" {were} in the organization before.");
    }
    if done.came_before > 0 {
        first += &format!(" {} of them came with an earlier run.", done.came_before);
    }
    if done.names_right > 0 {
        let have = many(done.names_right, "of them has", "of them have");
        first += &format!(" {have} the sign-in name here now that authentik has.");
    }
    let mut said = vec![first];
    if !done.left_out.is_empty() {
        said.push(list("Not brought:", &done.left_out));
    }
    if !done.need_a_letter.is_empty() {
        let title = "Came without a password. An admin has a link sent to each of them, from their page here:";
        said.push(list(title, &done.need_a_letter));
    }
    if !done.wrote_login.is_empty() {
        let title = "Wrote the sign-in name themselves that they have in authentik:";
        said.push(list(title, &done.wrote_login));
    }
    if done.may_have_written > 0 {
        let who = match done.may_have_written {
            1 => "Of 1 person nobody can say whether they".to_owned(),
            more => format!("Of {more} people nobody can say whether they"),
        };
        let page = if done.not_on_the_page {
            "A new page names them: give the same command without --move."
        } else {
            "The page that the owner read names them."
        };
        said.push(format!(
            "{who} wrote the sign-in name themselves that they have in authentik. {page} Look whether it is their own before you switch an app that is told one."
        ));
    }
    said.extend(other_logins(done));
    said
}

/// Those who are here with a sign-in name that is not the one there.
fn other_logins(done: &Done) -> impl Iterator<Item = String> {
    let all = [
        ("Have another sign-in name there by now:", &done.other_login),
        (
            "Are here, and are disabled in authentik or gone from it:",
            &done.gone,
        ),
    ];
    let all = all.into_iter().filter(|(_, who)| !who.is_empty());
    all.map(|(title, who)| list(title, who))
}

/// It is so for everybody, and not for one person.
pub fn refused_as(why: MoveRefused, exit: Exit) -> Problem {
    let (says, fix) = Named::why_of(why);
    Problem::new(exit, why.code(), says, fix)
}

/// Each reason once, with everybody of whom it is so.
pub fn list(title: &str, all: &[Named]) -> String {
    let mut by_why: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for one in all {
        let who = format!("    {} ({})", one.name, one.address);
        by_why.entry(one.why_and_fix()).or_default().push(who);
    }
    let mut lines = vec![title.to_owned()];
    for (why, who) in by_why {
        lines.push(format!("  {why}"));
        lines.extend(who);
    }
    lines.join("\n")
}

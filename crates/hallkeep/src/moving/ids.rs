//! Keeping as whom the apps know those who came (ticket 36d-2b). An app has to be here for it, and nobody may have
//! opened it through Hallkeep yet, so it is done by the same command once the files are applied. Each app is looked
//! at as a whole before any of its ids is kept.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_cli::{Exit, Problem};
use hallkeep_core::{
    AppComes, IdAtApp, KeptId, KeptOtherwise, MoveId, MoveList, MoveRefused, OrganizationId,
    PerhapsAnother, PersonComes, Ref, WhyNoId, day_and_time,
};
use hallkeep_store::Store;
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::bring::{Named, list, refused_as};
use super::{many, stored};

/// Whoever has their id kept begins no sign-in to an app until all of these are.
const AT_ONCE: usize = 500;
/// So many people are shown for each app, to hold their ids against what the app itself has.
const TO_COMPARE: usize = 3;

pub struct Ids<'a> {
    pub store: &'a Store,
    pub to: OrganizationId,
    pub by: (MoveId, [u8; 32]),
    pub agreed: &'a MoveList,
    /// So many are here with a sign-in name that is not what they sign in with there. Some are gone from there.
    pub other_logins: usize,
    /// So many have one there that they wrote themselves.
    pub wrote_logins: usize,
}

pub struct AtApp<'a> {
    app: &'a AppComes,
    name: &'a str,
    is_here: bool,
    /// So many of those whom the owner read could find something of theirs in it.
    of: usize,
    /// Of so many of them an id is kept by now.
    kept: usize,
    new: usize,
    /// Why no more are kept.
    none: Option<WhyNone>,
    /// Those of whom none is kept.
    not: Vec<Named>,
    /// Of so many it is told a sign-in name that is not the one there.
    other_logins: usize,
    wrote_logins: usize,
    /// Those of whom one is kept that is not, or not surely, the one that authentik tells today.
    otherwise: Vec<KeptOtherwise>,
    compare: Vec<(&'a PersonComes, &'a str)>,
    /// What is here may be another app than the one there.
    perhaps_another: Option<&'a PerhapsAnother>,
}

pub struct WhyNone {
    code: &'static str,
    why: String,
    fix: String,
}

pub type Tries = BTreeMap<String, Option<Tried>>;

/// What came of it at one app.
pub enum Tried {
    NotHere,
    None(WhyNone),
    /// So many are new. And of whom none can be kept.
    Done(usize, BTreeMap<String, Named>),
}

impl<'a> Ids<'a> {
    /// What came of it at each app, by its short name there.
    pub async fn keep(&self, now: &MoveList) -> Result<Tries, Problem> {
        let mut tried = Tries::new();
        for app in &self.agreed.apps {
            let Some(name) = app.name.as_deref() else {
                continue;
            };
            let came_to = if self.agreed.ids_of(app).is_empty() {
                none_was_to_come(app)
            } else {
                let kept = self.at(app, name, now).await;
                let kept = kept.map_err(|problem| {
                    problem.and(&format!(
                        "It stopped at the ids of {name}. Those that were kept stay. Give the same command again before anybody opens an app from here."
                    ))
                })?;
                Some(kept)
            };
            tried.insert(app.app.clone(), came_to);
        }
        Ok(tried)
    }

    /// What is there by now says who is known, whoever kept it. So `now` and `kept` are read after [`Self::keep`].
    pub fn came_to(
        &self,
        mut tried: Tries,
        now: &'a MoveList,
        kept: &'a [KeptId],
    ) -> Vec<AtApp<'a>> {
        let apps = self.agreed.apps.iter().filter_map(|app| {
            let (name, tried) = (app.name.as_deref()?, tried.remove(&app.app)?);
            self.come_to(app, name, tried, (now, kept))
        });
        apps.collect()
    }

    /// None where there is nothing to say.
    fn come_to(
        &self,
        app: &'a AppComes,
        name: &'a str,
        tried: Option<Tried>,
        (now, kept): (&'a MoveList, &'a [KeptId]),
    ) -> Option<AtApp<'a>> {
        let has: BTreeMap<&str, &str> = kept
            .iter()
            .filter(|one| one.app == name)
            .filter_map(|one| Some((one.id_there.as_deref()?, one.called.as_str())))
            .collect();
        let otherwise = now.kept_otherwise(app, kept);
        if tried.is_none() && has.is_empty() {
            return None;
        }
        let ids = self.agreed.ids_of(app);
        // Whoever cannot open it there has nothing in it, unless there is an id of them.
        let without = app.without.iter().filter(|(who, _)| {
            has.contains_key(who.as_str()) || !app.lose_nothing.contains(who.as_str())
        });
        let without: BTreeMap<&str, WhyNoId> =
            without.map(|(who, why)| (who.as_str(), *why)).collect();
        let mut who: BTreeSet<&str> = ids.keys().chain(without.keys()).copied().collect();
        // Where the page had no id to read, those that are kept from before are there all the same.
        if matches!(tried, Some(Tried::None(_))) {
            who.extend(has.keys());
        }
        let (new, none, mut why_not, is_here) = match tried {
            Some(Tried::NotHere) => (0, None, BTreeMap::new(), false),
            Some(Tried::None(none)) => (0, Some(none), BTreeMap::new(), true),
            Some(Tried::Done(new, not)) => (new, None, not, true),
            None => (0, None, BTreeMap::new(), true),
        };
        let mut not = Vec::new();
        if is_here && none.is_none() {
            for person in who.iter().filter(|person| !has.contains_key(*person)) {
                let as_read = || {
                    let (one, why) = (self.agreed.people.get(*person)?, without.get(person)?);
                    let fix = "The owner read it on the page. If they have something in this app, join it by hand there.";
                    Some(Named::of(
                        one,
                        why.code(),
                        why.says().to_owned(),
                        fix.to_owned(),
                    ))
                };
                not.extend(why_not.remove(*person).or_else(as_read));
            }
        }
        let perhaps_another = now.apps.iter().find(|one| one.app == app.app);
        let perhaps_another = perhaps_another
            .filter(|_| is_here)
            .and_then(|one| one.perhaps_another.as_ref());
        if perhaps_another.is_some() {
            not.iter_mut().for_each(Named::of_perhaps_another);
        }
        not.sort_by(Named::in_order);
        let mut told = now.told_logins().map(|one| &one.app);
        let is_told = app.tells_login || told.any(|one| *one == app.app);
        let mut compare: Vec<_> = Vec::new();
        let others: BTreeSet<&str> = otherwise.iter().map(|one| one.person.as_str()).collect();
        for person in who.iter().filter(|person| !others.contains(*person)) {
            compare.extend(
                self.agreed
                    .people
                    .get(*person)
                    .zip(has.get(person).copied()),
            );
        }
        compare.sort_by(|(a, _), (b, _)| (&a.name, &a.login).cmp(&(&b.name, &b.login)));
        compare.truncate(TO_COMPARE);
        Some(AtApp {
            app,
            name,
            is_here,
            of: who.len(),
            kept: who
                .iter()
                .filter(|person| has.contains_key(*person))
                .count(),
            new,
            none,
            not,
            other_logins: if is_told { self.other_logins } else { 0 },
            wrote_logins: if is_told { self.wrote_logins } else { 0 },
            otherwise,
            compare,
            perhaps_another,
        })
    }

    async fn at(&self, app: &AppComes, name: &str, now: &MoveList) -> Result<Tried, Problem> {
        let named = Ref::Name(name.to_owned());
        let held = match self.agreed.held_ids(now, app) {
            Ok(held) => held,
            Err(why) => {
                return Ok(Tried::None(WhyNone {
                    code: why.code(),
                    why: why.says(),
                    fix: why.fix().to_owned(),
                }));
            }
        };
        let store = self.store;
        let looked = store.look_at_app_person_ids(self.to, &named, &held.keep);
        let looked = match looked.await.map_err(stored)? {
            None => return Ok(Tried::NotHere),
            Some(Err(refused)) => return Ok(none_for(refused)),
            Some(Ok(looked)) => looked,
        };
        let mut refused = looked.refused;
        let to_keep = held.keep.iter();
        let to_keep = to_keep
            .filter(|(who, _)| !looked.kept.contains(*who) && !refused.contains_key(*who))
            .map(|(who, one)| (who.clone(), one.clone()));
        let (together, others): (Vec<_>, Vec<_>) =
            to_keep.partition(|(who, _)| looked.together.contains(who));
        let mut new = 0;
        let together = (!together.is_empty()).then_some(&together[..]);
        for portion in together.into_iter().chain(others.chunks(AT_ONCE)) {
            let mut portion: BTreeMap<String, IdAtApp> = portion.iter().cloned().collect();
            // Somebody can have opened it since the look. They are left out, and the others are kept.
            while !portion.is_empty() {
                let now = OffsetDateTime::now_utc();
                let kept = store.keep_app_person_ids(self.to, self.by, &named, &portion, now);
                match kept.await.map_err(stored)? {
                    Ok(()) => {
                        new += portion.len();
                        break;
                    }
                    Err((Some(who), why)) => {
                        if portion.remove(&who).is_none() {
                            return Err(refused_as(why, Exit::Failed));
                        }
                        refused.insert(who, why);
                    }
                    Err((None, why @ (MoveRefused::NotAgreed | MoveRefused::Changed))) => {
                        return Err(refused_as(why, Exit::Conflict));
                    }
                    Err((None, why)) => return Ok(none_for(why)),
                }
            }
        }
        let person = |who: &String| self.agreed.people.get(who);
        let as_read = held.not.iter().filter_map(|(who, why)| {
            let fix = why.fix().to_owned();
            let named = Named::of(person(who)?, why.code(), why.says(), fix);
            Some((who.clone(), named))
        });
        let here = refused.iter().filter_map(|(who, why)| {
            let person = person(who)?;
            let named = match why {
                MoveRefused::Nobody => Named::of(
                    person,
                    why.code(),
                    "They were not brought.".to_owned(),
                    "Bring them first. Why they did not come is said above.".to_owned(),
                ),
                why => Named::refused(person, *why),
            };
            Some((who.clone(), named))
        });
        Ok(Tried::Done(new, as_read.chain(here).collect()))
    }
}

fn none_for(refused: MoveRefused) -> Tried {
    let (why, fix) = Named::why_of(refused);
    Tried::None(WhyNone {
        code: refused.code(),
        why,
        fix,
    })
}

/// The owner read already that it keeps none. Nothing is said of one where that is no loss.
fn none_was_to_come(app: &AppComes) -> Option<Tried> {
    let (why, fix) = match &app.ids {
        hallkeep_core::IdsOf::Nobody(why) => why.says()?,
        _ if app.without.is_empty() => return None,
        _ => (
            "Of nobody who comes there is an id that can be kept.",
            "The page that the owner read has why, for each of them.",
        ),
    };
    Some(Tried::None(WhyNone {
        code: "no_ids_read",
        why: why.to_owned(),
        fix: fix.to_owned(),
    }))
}

/// It is said at each run, since nobody can see here whether an owner has read it.
const ANOTHER_APP: &str = "If it is the same app at another address, this is right. If they are two, whoever opens the one here could be taken for somebody else in it: let nobody open it from here, and do what docs/moving says under \"Two apps with one short name\".";

/// The way out for somebody whom such an app knows already. To add it anew under its name would be the wrong one, if
/// it is another: it would get the ids of the one there.
pub const SETTLE_FIRST: &str = "First settle what is said above. Only if it is the same app, add it anew: docs/moving says how, under \"An app that was told of somebody too early\".";

fn may_be_another(app: &AppComes, one: &PerhapsAnother) -> String {
    format!(
        "It may be another app than {} at authentik: both have this short name, and nothing shows that they are one. The one there {}. The one here, {}, {}. {ANOTHER_APP}",
        app.title,
        one.there.says(),
        one.title,
        one.here.says()
    )
}

/// The same of every app, for a run that ends before it comes to them.
pub fn perhaps_others(now: &MoveList) -> Vec<String> {
    let all = now.apps.iter().filter_map(|app| {
        let (one, name) = (app.perhaps_another.as_ref()?, app.name.as_deref()?);
        Some(format!(
            "{} ({name}): {}",
            app.title,
            may_be_another(app, one)
        ))
    });
    all.collect()
}

/// What to do about an id that is another by now.
fn put_right(one: &KeptOtherwise, perhaps_another: bool) -> &'static str {
    if one.told && perhaps_another {
        SETTLE_FIRST
    } else if one.told {
        "The app was told of them by it already, or can have been, so it stays. Change it back there, or add the app anew: docs/moving says how, under \"An app that was told of somebody too early\"."
    } else {
        "No app was told of them by it. If the one there is right, ask an owner anew, with the same command without --move: the next yes puts it right, where nobody else keeps it."
    }
}

impl AtApp<'_> {
    pub fn json(&self) -> Value {
        let compare = self.compare.iter().map(|(person, called)| {
            json!({ "name": person.name, "address": person.address, "id": called })
        });
        let otherwise = self.otherwise.iter().map(|one| {
            json!({
                "name": one.name, "address": one.address, "id": one.id_here,
                "id_there": one.id_there, "now_of": one.now_of, "told": one.told,
                "code": if one.is_wrong() { "kept_otherwise" } else { "kept_not_compared" },
                "fix": one.is_wrong().then(|| put_right(one, self.perhaps_another.is_some())),
            })
        });
        let mut said = json!({
            "app": self.app.app, "name": self.name, "title": self.app.title, "of": self.of,
            // Whether it is here nobody looked at, where none could be kept anyway.
            "is_here": (self.none.is_none() || self.kept > 0).then_some(self.is_here),
            "kept": self.kept,
            "kept_before": self.kept.saturating_sub(self.new),
            "kept_otherwise": otherwise.collect::<Vec<_>>(),
            "told_another_sign_in_name": self.other_logins,
            "told_sign_in_name_they_wrote": self.wrote_logins,
            "not_kept": self.not.iter().map(Named::json).collect::<Vec<_>>(),
            "compare": compare.collect::<Vec<_>>(),
            "perhaps_another": self.perhaps_another.map(|one| json!({
                "title": one.title, "here": one.here, "there": one.there, "fix": ANOTHER_APP,
            })),
        });
        let none = self.none.as_ref();
        let none = none.map(|one| json!({ "code": one.code, "detail": one.why, "fix": one.fix }));
        if let (Value::Object(said), Some(Value::Object(none))) = (&mut said, none) {
            said.extend(none);
        }
        said
    }

    fn words(&self) -> String {
        let called = format!("{} ({})", self.app.title, self.name);
        let (wrong, open): (Vec<_>, Vec<_>) = self.otherwise.iter().partition(|one| one.is_wrong());
        let mut said = match &self.none {
            Some(WhyNone { why, fix, .. }) if self.kept == 0 => format!(
                "{called}: no ids are kept. {why} {fix}\n  Until then it takes everybody who comes from here for somebody new."
            ),
            Some(WhyNone { why, fix, .. }) => format!(
                "{called}: no more ids are kept than the {} from before, of {}. {why} {fix}\n  Whoever has none it takes for somebody new.",
                self.kept, self.of
            ),
            None if self.otherwise.is_empty()
                && self.other_logins + self.wrote_logins == 0
                && self.perhaps_another.is_none() =>
            {
                format!("{called}: it knows {} of {} again.", self.kept, self.of)
            }
            None => format!("{called}: an id is kept of {} of {}.", self.kept, self.of),
        };
        if let Some(one) = self.perhaps_another {
            said += &format!("\n{}", may_be_another(self.app, one));
        }
        if self.wrote_logins > 0 {
            said += &format!(
                "\nIt is also told a sign-in name, and {} theirs themselves, as said above. Before you switch this app, look whether it is their own.",
                many(self.wrote_logins, "person wrote", "people wrote")
            );
        }
        if self.other_logins > 0 {
            said += &format!(
                "\nIt is also told a sign-in name, and {} here with one that is not what they sign in with there, as said above. Where it is not their own, do not switch this app: with another person's they could find that person's things.",
                many(self.other_logins, "person is", "people are")
            );
        }
        if !wrong.is_empty() {
            said += &format!(
                "\n{} by another id than authentik tells it today. Do not switch this app: they could find somebody else's things in it, or none.",
                many(wrong.len(), "is known to it", "are known to it")
            );
            for one in wrong {
                said += &format!("\n    {} ({}): {} here", one.name, one.address, one.id_here);
                if let Some(there) = &one.id_there {
                    said += &format!(", {there} there");
                }
                if let Some(now) = &one.now_of {
                    said += &format!(". There {} is {now} by now", one.id_here);
                }
                said += &format!(". {}", put_right(one, self.perhaps_another.is_some()));
            }
        }
        if !open.is_empty() {
            said += &format!(
                "\nOf {} authentik does not say what it tells the app today, so nobody can say whether the id that is kept is still right.",
                many(open.len(), "person", "people")
            );
        }
        if !self.not.is_empty() {
            let title = format!(
                "{} not, and would start from nothing in it:",
                many(self.not.len(), "is", "are")
            );
            said += &format!("\n{}", list(&title, &self.not));
        }
        if !self.compare.is_empty() {
            said +=
                "\nBefore you switch it, look in the app itself whether it has these ids for them:";
            for (person, called) in &self.compare {
                said += &format!("\n    {} ({}): {called}", person.name, person.address);
            }
        }
        said
    }
}

pub fn words(apps: &[AtApp<'_>], until: OffsetDateTime) -> Vec<String> {
    let here = apps.iter().filter(|one| one.is_here);
    let mut said: Vec<_> = here.map(AtApp::words).collect();
    let missing = apps.iter().filter(|one| !one.is_here);
    let missing: Vec<_> = missing.map(|one| one.name).collect();
    if !missing.is_empty() {
        let (is, them) = if missing.len() == 1 {
            ("is", "its file")
        } else {
            ("are", "their files")
        };
        said.push(format!(
            "Not here yet {is} {}. Plan and apply {them}, the groups first. Then give this same command once more, until {}: it keeps the ids by which the apps know people. Before that, switch none of them and let nobody open one from here, since it would take them for somebody new.",
            missing.join(", "),
            day_and_time(until)
        ));
    }
    said
}

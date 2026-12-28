//! Keeping as whom the apps know those who came (ticket 36d-2b). An app has to be here for it, and nobody may have
//! opened it through Hallkeep yet, so it is done by the same command once the files are applied. Each app is looked
//! at as a whole before any of its ids is kept.

use std::collections::BTreeMap;

use hallkeep_cli::{Exit, Problem};
use hallkeep_core::{
    AppComes, IdAtApp, MoveId, MoveList, MoveRefused, OrganizationId, PersonComes, Ref,
    day_and_time,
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
    pub now: &'a MoveList,
}

pub struct AtApp<'a> {
    app: &'a AppComes,
    name: &'a str,
    /// Of so many the owner read an id.
    of: usize,
    came_to: CameTo<'a>,
}

enum CameTo<'a> {
    /// The app is not here yet.
    NotHere,
    None {
        code: &'static str,
        why: String,
        fix: String,
    },
    Kept {
        new: usize,
        before: usize,
        not: Vec<Named>,
        compare: Vec<(&'a PersonComes, String)>,
    },
}

impl<'a> Ids<'a> {
    pub async fn keep(&self) -> Result<Vec<AtApp<'a>>, Problem> {
        let mut apps = Vec::new();
        for app in &self.agreed.apps {
            let Some(name) = app.name.as_deref() else {
                continue;
            };
            let of = self.agreed.ids_of(app).len();
            let came_to = if of == 0 {
                let Some(none) = none_was_to_come(app) else {
                    continue;
                };
                none
            } else {
                let kept = self.at(app, name).await;
                kept.map_err(|problem| {
                    problem.and(&format!(
                        "It stopped at the ids of {name}. Those that were kept stay. Give the same command again before anybody opens an app from here."
                    ))
                })?
            };
            apps.push(AtApp {
                app,
                name,
                of,
                came_to,
            });
        }
        Ok(apps)
    }

    async fn at(&self, app: &'a AppComes, name: &str) -> Result<CameTo<'a>, Problem> {
        let named = Ref::Name(name.to_owned());
        let held = match self.agreed.held_ids(self.now, app) {
            Ok(held) => held,
            Err(why) => {
                return Ok(CameTo::None {
                    code: why.code(),
                    why: why.says(),
                    fix: why.fix().to_owned(),
                });
            }
        };
        let store = self.store;
        let looked = store.look_at_app_person_ids(self.to, &named, &held.keep);
        let looked = match looked.await.map_err(stored)? {
            None => return Ok(CameTo::NotHere),
            Some(Err(refused)) => return Ok(none_for(refused)),
            Some(Ok(looked)) => looked,
        };
        let mut refused = looked.refused;
        let to_keep = held.keep.iter();
        let to_keep = to_keep
            .filter(|(who, _)| !looked.kept.contains(*who) && !refused.contains_key(*who))
            .map(|(who, one)| (who.clone(), one.clone()));
        // Two can have each other's id by now, so those are all put right at once and before the others.
        let (wrong, others): (Vec<_>, Vec<_>) =
            to_keep.partition(|(who, _)| looked.put_right.contains(who));
        let mut new = 0;
        let wrong = (!wrong.is_empty()).then_some(&wrong[..]);
        for portion in wrong.into_iter().chain(others.chunks(AT_ONCE)) {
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
        let is_kept = held
            .keep
            .iter()
            .filter(|(who, _)| !refused.contains_key(*who));
        let is_kept = is_kept.filter_map(|(who, one)| {
            let person = self.agreed.people.get(who)?;
            Some((person, one.called.clone()))
        });
        let mut compare: Vec<_> = is_kept.collect();
        compare.sort_by(|(a, _), (b, _)| (&a.name, &a.login).cmp(&(&b.name, &b.login)));
        compare.truncate(TO_COMPARE);
        let person = |who: &String| self.agreed.people.get(who);
        let as_read = held.not.iter().filter_map(|(who, why)| {
            let fix = why.fix().to_owned();
            Some(Named::of(person(who)?, why.code(), why.says(), fix))
        });
        let here = refused.iter().filter_map(|(who, why)| {
            let person = person(who)?;
            Some(match why {
                MoveRefused::Nobody => Named::of(
                    person,
                    why.code(),
                    "They were not brought.".to_owned(),
                    "Bring them first. Why they did not come is said above.".to_owned(),
                ),
                why => Named::refused(person, *why),
            })
        });
        let mut not: Vec<_> = as_read.chain(here).collect();
        not.sort_by(Named::in_order);
        Ok(CameTo::Kept {
            new,
            before: looked.kept.len(),
            not,
            compare,
        })
    }
}

fn none_for<'a>(refused: MoveRefused) -> CameTo<'a> {
    let (why, fix) = Named::why_of(refused);
    CameTo::None {
        code: refused.code(),
        why,
        fix,
    }
}

/// The owner read already that it keeps none. Nothing is said of one where that is no loss.
fn none_was_to_come<'a>(app: &AppComes) -> Option<CameTo<'a>> {
    let (why, fix) = match &app.ids {
        hallkeep_core::IdsOf::Nobody(why) => why.says()?,
        _ if app.without.is_empty() => return None,
        _ => (
            "Of nobody who comes there is an id that can be kept.",
            "The page that the owner read has why, for each of them.",
        ),
    };
    Some(CameTo::None {
        code: "no_ids_read",
        why: why.to_owned(),
        fix: fix.to_owned(),
    })
}

impl AtApp<'_> {
    pub fn json(&self) -> Value {
        let mut said = json!({
            "app": self.app.app, "name": self.name, "title": self.app.title, "of": self.of,
            "kept": 0, "is_here": !matches!(self.came_to, CameTo::NotHere),
        });
        let more = match &self.came_to {
            CameTo::NotHere => json!({}),
            CameTo::None { code, why, fix } => {
                json!({ "is_here": null, "code": code, "detail": why, "fix": fix })
            }
            CameTo::Kept {
                new,
                before,
                not,
                compare,
            } => json!({
                "kept": new + before,
                "kept_before": before,
                "not_kept": not.iter().map(Named::json).collect::<Vec<_>>(),
                "compare": compare.iter().map(|(person, called)| json!({
                    "name": person.name, "address": person.address, "id": called,
                })).collect::<Vec<_>>(),
            }),
        };
        if let (Value::Object(said), Value::Object(more)) = (&mut said, more) {
            said.extend(more);
        }
        said
    }
}

pub fn words(apps: &[AtApp<'_>], until: OffsetDateTime) -> Vec<String> {
    let mut said = Vec::new();
    for one in apps {
        let title = &one.app.title;
        match &one.came_to {
            CameTo::NotHere => {}
            CameTo::None { why, fix, .. } => said.push(format!(
                "{title} ({}): no ids are kept. {why} {fix}\n  Until then it takes everybody who comes from here for somebody new.",
                one.name
            )),
            CameTo::Kept {
                new,
                before,
                not,
                compare,
            } => {
                let kept = new + before;
                let mut lines = format!(
                    "{title} ({}): it knows {kept} of {} again.",
                    one.name, one.of
                );
                if !not.is_empty() {
                    let title = format!("{} not, and would start from nothing in it:", many(not.len(), "is", "are"));
                    lines += &format!("\n{}", list(&title, not));
                }
                if !compare.is_empty() {
                    lines += "\nBefore you switch it, look in the app itself whether it has these ids for them:";
                    for (person, called) in compare {
                        lines += &format!("\n    {} ({}): {called}", person.name, person.address);
                    }
                }
                said.push(lines);
            }
        }
    }
    let missing = apps
        .iter()
        .filter(|one| matches!(one.came_to, CameTo::NotHere));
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

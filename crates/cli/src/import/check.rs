//! An authentik held against a Hallkeep, right before an app is moved: who gets in here and not there comes
//! first, since that must not be. Then whether the app would know people again, which says whether to switch it.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_authentik::{
    Access, App, Authentik, Connection, Moving, Said as TheySay, TheirApp, TheirPerson, Told,
    ToldTo, Why, seen,
};
use hallkeep_core::{KnownAgain, SignsInBy, WhyNoIds, is_back_address, plain_or};
use serde_json::{Value, json};

use super::look::template_of;
use super::{AT_ONCE, IDS, Noted, many, not_read, some, with};
use crate::problem::{Exit, Problem};
use crate::run::{ALL, Done, Said};
use crate::server::{Ask, Server};
use crate::shown::{flag, items, joined, text, time};
use crate::templates;

/// What Hallkeep has. People are named by their addresses in small letters, as they are compared.
#[derive(Default)]
struct Here {
    /// By id.
    people: BTreeMap<String, String>,
    groups: Vec<GroupHere>,
    /// Who can open each app, by its short name and with their ids.
    apps: BTreeMap<String, BTreeSet<String>>,
    /// To how many other organizations each is open.
    others: BTreeMap<String, usize>,
    /// What each is called, and how it signs people in.
    by: BTreeMap<String, (String, SignsInBy)>,
}

impl Here {
    /// Those whose address nobody else here has, each with their id.
    fn by_address(&self) -> BTreeMap<&str, &str> {
        let mut found = BTreeMap::new();
        let mut shared = BTreeSet::new();
        for (id, address) in &self.people {
            if address.is_empty() || found.insert(&**address, &**id).is_some() {
                shared.insert(&**address);
            }
        }
        found.retain(|address, _| !shared.contains(address));
        found
    }
}

/// How each app would know those of whom Hallkeep was asked, by their ids here, or why nothing can be asked of it.
/// There is no reason for one that is a mere link, or that is connected in a way that is not here.
type Again = BTreeMap<TheirApp, Result<Known, Option<WhyNoIds>>>;

/// Of each what the server says, and until when it keeps no id for the app, if it says that.
#[derive(Default)]
struct Known {
    people: BTreeMap<String, String>,
    no_ids_until: Value,
}

struct GroupHere {
    name: String,
    external_id: String,
    members: BTreeSet<String>,
}

pub async fn check(
    authentik: &Authentik,
    server: &Server,
    only: &[String],
    noted: &[Noted],
) -> Done {
    let mut moving = authentik.read(&[]).await.map_err(not_read)?;
    // Before any of them goes, since a name can hang on the others.
    let mut named = moving.app_names();
    if !only.is_empty() {
        let is_meant = |id: &TheirApp, one: &String| {
            id.0 == one.trim() || named.get(id).is_some_and(|name| name == one.trim())
        };
        for one in only {
            if !moving.apps.keys().any(|id| is_meant(id, one)) {
                return Err(Problem::new(
                    Exit::NotFound,
                    "app_not_found",
                    format!(
                        "That authentik has no app with the short name {}.",
                        seen(one)
                    ),
                    "Give the short name that it has in its address there. \"hallkeep import authentik look\" lists them.",
                ));
            }
        }
        moving
            .apps
            .retain(|id, _| only.iter().any(|one| is_meant(id, one)));
        named.retain(|id, _| moving.apps.contains_key(id));
    }
    let said = authentik.says(&moving).await.map_err(not_read)?;
    let told = authentik.told(&moving, &said).await.map_err(not_read)?;
    let here = ask(server, &named).await?;
    let again = known_again(server, &moving, &named, &told, &here).await?;
    let all = only.is_empty();
    let answer = compared(&moving, &named, &said, &here, &again, noted, all);
    let organization = json!({ "organization": text(&server.me, "/title") });
    let answer = with(answer, organization);
    // Of an app that is not here yet nobody asks whether to switch it, unless they name it.
    let is_no_question = |app: &Value| only.is_empty() && !flag(app, "/is_here");
    let mut apps = items(&answer, "/apps").iter();
    if apps.all(|app| is_no_question(app) || may_be_switched(app)) {
        Ok(Said::new(answer, words))
    } else {
        let words = words(&answer);
        Err(Problem::not_yet(answer, words))
    }
}

/// What the app would be told is known only to the server, which says of each whether it is the same as there.
async fn known_again(
    server: &Server,
    moving: &Moving,
    named: &BTreeMap<TheirApp, String>,
    told: &ToldTo,
    here: &Here,
) -> Result<Again, Problem> {
    let there = There::of(moving);
    let mut again = Again::new();
    for (id, app) in &moving.apps {
        let Some(name) = named.get(id).filter(|name| here.apps.contains_key(*name)) else {
            continue;
        };
        let told = match (&app.connection, told.get(id)) {
            (Connection::Oidc(_), Some(Some(told))) => Ok(told),
            (Connection::Oidc(_), _) => Err(Some(WhyNoIds::Fails)),
            (Connection::FrontCheck { .. }, _) => Err(Some(WhyNoIds::Proxy)),
            (Connection::Saml(_), _) => Err(Some(WhyNoIds::Saml)),
            (Connection::None, _) => Err(None),
        };
        let told = match told {
            Ok(told) => told,
            Err(why) => {
                again.insert(id.clone(), Err(why));
                continue;
            }
        };
        let (mut asked, named_otherwise) = told_there(moving, told, &there, here);
        // Of whoever can open it here and is not found there, only the server knows whether they came from there.
        let open_here = here.apps.get(name).into_iter().flatten();
        let is_asked: BTreeSet<_> = asked.iter().map(|one| text(one, "/person")).collect();
        let others =
            open_here.filter(|id| !is_asked.contains(*id) && !named_otherwise.contains(*id));
        asked.extend(others.map(|id| json!({ "person": id })));
        let mut known = BTreeMap::new();
        let mut no_ids_until = Value::Null;
        for some in asked.chunks(AT_ONCE) {
            let path = ["apps", name, "people", "known-again"];
            let ask = Ask::post(&path, json!({ "people": some }));
            let answer = server.ask(ask.again("Nothing was changed. Check again."));
            let answer = answer.await?;
            let each = items(&answer, "/people").iter();
            known.extend(each.map(|one| (text(one, "/person"), text(one, "/known"))));
            no_ids_until = answer.get("no_ids_until").cloned().unwrap_or_default();
        }
        let named_otherwise = named_otherwise.into_iter();
        known.extend(named_otherwise.map(|id| (id, NAMED_OTHERWISE.to_owned())));
        let people = judged(known, &there, here);
        let known = Known {
            people,
            no_ids_until,
        };
        again.insert(id.clone(), Ok(known));
    }
    Ok(again)
}

/// The app is told a sign-in name there that is none, and from here it would be told the real one.
const NAMED_OTHERWISE: &str = "named_otherwise";
/// They can open the app here, and it may know them from there. But nobody there has their address for themselves.
const NOT_FOUND: &str = "not_found_there";

/// What the app is told there today, of those who are here and can be told apart in both. Beside them those for whom
/// it is told another sign-in name there than they have: the server never tells that one.
fn told_there(
    moving: &Moving,
    told: &Told,
    there: &There,
    here: &Here,
) -> (Vec<Value>, BTreeSet<String>) {
    let members = here.by_address();
    let (mut all, mut named_otherwise) = (Vec::new(), BTreeSet::new());
    for (person, id) in &told.ids {
        let address = there.people.get(person);
        let member = address.and_then(|address| members.get(&**address));
        let (Some(member), Some(one)) = (member, moving.people.get(person)) else {
            continue;
        };
        let login = &one.known_as.login;
        let name = told.names.get(person);
        if name.is_some_and(|name| name != login) {
            named_otherwise.insert((*member).to_owned());
            continue;
        }
        // Whoever has the address there now can be another than when they came, and the server looks.
        let mut one = json!({ "person": member, "person_there": one.known_as.uuid, "id": id });
        // Where authentik does not say whether the app is told it, it may be.
        if told.login != Some(false)
            && let Some(one) = one.as_object_mut()
        {
            one.insert("sign_in_name".to_owned(), login.as_str().into());
        }
        all.push(one);
    }
    (all, named_otherwise)
}

/// Whoever was not found there and may still be known to the app holds it up. Whoever only joined here does not, and
/// is among those who were not looked at.
fn judged(known: BTreeMap<String, String>, there: &There, here: &Here) -> BTreeMap<String, String> {
    let each = known.into_iter().filter_map(|(id, is)| {
        let is_new = || {
            let address = here.people.get(&id);
            address.is_some_and(|address| there.why(address) == "unknown_there")
        };
        let is = match &*is {
            is if is == KnownAgain::FromThere.as_str() => NOT_FOUND.to_owned(),
            is if is == KnownAgain::OnlyHere.as_str() && is_new() => return None,
            is if is == KnownAgain::OnlyHere.as_str() => NOT_FOUND.to_owned(),
            _ => is,
        };
        Some((id, is))
    });
    each.collect()
}

fn may_be_switched(app: &Value) -> bool {
    text(app, "/switch") == "yes"
}

async fn ask(server: &Server, named: &BTreeMap<TheirApp, String>) -> Result<Here, Problem> {
    let people = server.list(|| Ask::get(&["people"]), ALL).await?;
    let groups = server.list(|| Ask::get(&["groups"]), ALL).await?;
    let apps = server.list(|| Ask::get(&["apps"]), ALL).await?;
    let mut here = Here::default();
    let mut members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for person in items(&people, "/items") {
        let address = text(person, "/address").to_lowercase();
        for group in items(person, "/groups") {
            let members = members.entry(text(group, "/id")).or_default();
            members.insert(address.clone());
        }
        here.people.insert(text(person, "/id"), address);
    }
    let groups = items(&groups, "/items").iter().map(|group| GroupHere {
        name: text(group, "/name"),
        external_id: text(group, "/external_id"),
        members: members.remove(&text(group, "/id")).unwrap_or_default(),
    });
    here.groups = groups.collect();
    for app in items(&apps, "/items") {
        let name = text(app, "/name");
        if !named.values().any(|wanted| *wanted == name) {
            continue;
        }
        let path = ["apps", &name, "people"];
        let ask = || Ask::get(&path).with("opens", Some("true"));
        let opens = server.list(ask, ALL).await?;
        let opens = items(&opens, "/items").iter();
        let opens = opens.map(|one| text(one, "/person/id")).collect();
        let path = ["apps", &name, "organizations"];
        let open_to = server.list(|| Ask::get(&path), ALL).await?;
        let own = text(&server.me, "/id");
        let open_to = items(&open_to, "/items").iter();
        let others = open_to.filter(|one| flag(one, "/open") && text(one, "/id") != own);
        here.others.insert(name.clone(), others.count());
        let by = (text(app, "/title"), signs_in_by(app));
        here.by.insert(name.clone(), by);
        here.apps.insert(name, opens);
    }
    Ok(here)
}

/// As the store says it at the machine, and here out of the API's answer.
fn signs_in_by(app: &Value) -> SignsInBy {
    if app.pointer("/oidc").is_none_or(Value::is_null) {
        return SignsInBy::Saml;
    }
    let own = items(app, "/oidc/redirect_addresses").iter();
    let own = own.map(|one| text(one, ""));
    let own: Vec<_> = own.filter(|one| !is_back_address(one)).collect();
    let front_check = text(app, "/oidc/front_check_address");
    let host = front_check.split_once("://").map(|(_, rest)| rest);
    let host = host.and_then(|rest| rest.split('/').next());
    match host {
        Some(host) if own.is_empty() => SignsInBy::FrontCheck(host.to_owned()),
        _ => SignsInBy::Oidc(own),
    }
}

/// That the app here may be another than the one there. Only somebody who knows both can say, so a yes takes their word.
fn perhaps_another(app: &App, name: &str, here: &Here, noted: &[Noted]) -> Option<Value> {
    let (title, by) = here.by.get(name)?;
    let there = app.connection.signs_in_by()?;
    if by.same_as(&there).is_some() {
        return None;
    }
    let what = Noted::SameApp;
    let need = |detail: String, fix: &str, noted: bool| json!({ "code": what.as_str(), "detail": detail, "fix": fix, "noted": noted });
    if noted.contains(&what) {
        let detail = format!(
            "You said that it is the same app as {} there, which nothing here shows.",
            seen(&app.title)
        );
        return Some(need(detail, "There is nothing more to do about it.", true));
    }
    let detail = format!(
        "It may be another app than {} there: both have this short name, and nothing shows that they are one. The one there {}. The one here, {}, {}.",
        seen(&app.title),
        seen(&there.says()),
        seen(title),
        seen(&by.says())
    );
    let fix = "If they are two, whoever opens the one here could be taken for somebody else in it: let nobody open it from here, and do what docs/moving says under \"Two apps with one short name\".";
    Some(need(detail, fix, false))
}

/// What an address is there.
struct There {
    /// Those who come and have it for themselves.
    people: BTreeMap<TheirPerson, String>,
    addresses: BTreeSet<String>,
    disabled: BTreeSet<String>,
    shared: BTreeSet<String>,
    /// Those who come and cannot be found here: what they are called there, and why.
    not_found: BTreeMap<TheirPerson, (String, &'static str)>,
}

impl There {
    fn of(moving: &Moving) -> Self {
        let people = moving.reached().into_iter();
        let people: BTreeMap<_, _> = people
            .map(|(id, address)| (id, address.to_lowercase()))
            .collect();
        let shared = moving
            .left
            .iter()
            .filter(|left| matches!(left.why, Why::SameAddress(_)));
        let not_found = moving.people.iter();
        let not_found = not_found.filter(|(id, _)| !people.contains_key(id));
        let not_found = not_found.map(|(id, one)| {
            let why = match one.address {
                Some(_) => "several_there_have_the_address",
                None => "no_address_there",
            };
            (*id, (seen(&one.known_as.login), why))
        });
        Self {
            not_found: not_found.collect(),
            addresses: people.values().cloned().collect(),
            people,
            disabled: moving.disabled.values().map(|a| a.to_lowercase()).collect(),
            shared: shared.map(|left| left.called.to_lowercase()).collect(),
        }
    }

    /// Why somebody who gets in here does not there.
    fn why(&self, address: &str) -> &'static str {
        if self.disabled.contains(address) {
            "disabled_there"
        } else if self.shared.contains(address) {
            "several_have_the_address"
        } else if self.addresses.contains(address) {
            "not_open_there"
        } else {
            "unknown_there"
        }
    }

    /// Whom of these nobody can say anything about here.
    fn not_compared(&self, who: &BTreeSet<TheirPerson>) -> Vec<Value> {
        let not_found = who.iter().filter_map(|id| self.not_found.get(id));
        not_found
            .map(|(called, why)| json!({ "called": called, "why": why }))
            .collect()
    }

    fn named(&self, who: &BTreeSet<TheirPerson>) -> BTreeSet<String> {
        who.iter()
            .filter_map(|id| self.people.get(id).cloned())
            .collect()
    }
}

/// What the app needs on the day of the switch beside its three settings. Nothing here can see whether it is done.
fn needs(
    moving: &Moving,
    (id, app): (&TheirApp, &App),
    opens: &BTreeSet<TheirPerson>,
    here: &Here,
    differ: Option<(String, String)>,
    noted: &[Noted],
) -> Vec<Value> {
    let template = template_of(&templates::all(), id, app);
    let need = |what: Noted, detail: String, fix: &str| json!({ "code": what.as_str(), "detail": detail, "fix": fix, "noted": noted.contains(&what) });
    let mut needs = Vec::new();
    let mut groups = Vec::new();
    for (id, group) in &moving.groups {
        let title = &group.title;
        let id = id.0.to_string();
        let ours = here.groups.iter().find(|one| one.external_id == id);
        if group.members.is_disjoint(opens) || ours.is_some_and(|ours| ours.name == *title) {
            continue;
        }
        groups.push(match ours {
            Some(ours) => format!("{title} (here {})", ours.name),
            None => format!("{title} (not here at all)"),
        });
    }
    let rights = template.map(|(of, oidc)| (&of.title, oidc.rights_by_groups()));
    let reads_groups = !matches!(rights, Some((_, None)));
    if let Some((detail, fix)) = differ
        && reads_groups
    {
        needs.push(need(Noted::Members, detail, &fix));
    }
    if !groups.is_empty() && reads_groups {
        let how = match rights {
            Some((title, Some(how))) => format!(" In {title}: {how}"),
            _ => String::new(),
        };
        needs.push(need(
            Noted::Groups,
            format!("An app is told the names of a person's groups, and these have another name here: {}.{how}", some(&groups)),
            "If it gives rights by one of them, such as to its admins, write the new name into its settings as you switch it. Otherwise whoever has them by it is without them there, from their next sign-in on or in an account that is made anew, and nothing says so.",
        ));
    }
    if let Some((_, oidc)) = template
        && let Some(more) = oidc.moving()
    {
        needs.push(need(
            Noted::Accounts,
            more.to_owned(),
            "docs/moving says how, under \"What each app needs\".",
        ));
    }
    needs
}

fn compared(
    moving: &Moving,
    named: &BTreeMap<TheirApp, String>,
    said: &TheySay,
    here: &Here,
    again: &Again,
    noted: &[Noted],
    all: bool,
) -> Value {
    let there = There::of(moving);
    let mut members = BTreeSet::new();
    let mut shared_here = BTreeSet::new();
    for address in here.people.values() {
        if !members.insert(address.clone()) {
            shared_here.insert(address.clone());
        }
    }
    let shared_among = |who: &BTreeSet<String>| {
        let shared = who.intersection(&shared_here);
        let shared =
            shared.map(|one| json!({ "called": one, "why": "several_here_have_the_address" }));
        shared.collect::<Vec<_>>()
    };
    let mut same = true;
    let mut apps = Vec::new();
    for (id, app) in &moving.apps {
        let Some(name) = named.get(id) else { continue };
        let open_there = said.opens.get(id).cloned().unwrap_or_default();
        let mut not_compared = there.not_compared(&open_there);
        let could = there.named(&open_there);
        // authentik's own answer says nothing of these.
        let not_counted: Vec<_> = match &app.access {
            Access::Nobody { because, .. } => because
                .iter()
                .filter(|one| !one.is_answered())
                .map(ToString::to_string)
                .collect(),
            _ => Vec::new(),
        };
        let Some(open_here) = here.apps.get(name) else {
            same = false;
            apps.push(json!({
                "app": id.0, "name": name, "is_here": false, "both": 0, "only_here": [],
                "only_there": [], "not_members_yet": [], "not_compared": not_compared,
                "not_counted": not_counted, "switch": "no", "known_again": 0, "somebody_else": [], "another": [],
                "none_kept": [], "told_already": [], "told_another_name": [], "named_otherwise": [], "not_found_there": [],
                "not_looked_at": [], "not_known_why": null, "needs": [], "template": null,
                "other_organizations": 0, "no_ids_until": null,
            }));
            continue;
        };
        let address = |id: &String| here.people.get(id).cloned();
        let can: BTreeSet<String> = open_here.iter().filter_map(address).collect();
        let can = &can;
        let only_here = can.difference(&could);
        let only_here: Vec<_> = only_here
            .map(|address| json!({ "address": address, "why": there.why(address) }))
            .collect();
        let (only_there, not_yet): (Vec<_>, Vec<_>) = could
            .difference(can)
            .partition(|address| members.contains(*address));
        not_compared.extend(shared_among(&can.union(&could).cloned().collect()));
        same &= only_here.is_empty() && only_there.is_empty() && not_yet.is_empty();
        let both: BTreeSet<_> = can.intersection(&could).collect();
        let nobody = Known::default();
        let (known, why) = match again.get(id) {
            Some(Ok(known)) => (known, None),
            Some(Err(why)) => (&nobody, Some(*why)),
            None => (&nobody, Some(Some(WhyNoIds::Fails))),
        };
        let (known, no_ids_until) = (known.people.clone(), &known.no_ids_until);
        let named = |is: &str| {
            let who = known.iter().filter(|(_, known)| *known == is);
            who.filter_map(|(id, _)| address(id)).collect::<Vec<_>>()
        };
        let who = |is: KnownAgain| named(is.as_str());
        let (not_found, named_otherwise) = (named(NOT_FOUND), named(NAMED_OTHERWISE));
        let mut known = known.clone();
        known.retain(|_, is| is != NOT_FOUND);
        let (again, another) = (who(KnownAgain::Same), who(KnownAgain::Another));
        let somebody_else = who(KnownAgain::SomebodyElse);
        let (none, told) = (who(KnownAgain::NoneKept), who(KnownAgain::ToldAlready));
        let told_another_name = who(KnownAgain::ToldAnotherName);
        // Whatever else the server says of somebody is no yes.
        let is_known = again.len() == known.len();
        let perhaps_another = perhaps_another(app, name, here, noted);
        let more = match why {
            Some(_) => Vec::new(),
            None => {
                let who = can.union(&could).filter(|one| {
                    there.addresses.contains(*one)
                        && members.contains(*one)
                        && !shared_here.contains(*one)
                });
                let differ = differ(&groups(moving, &there, here, &who.cloned().collect()), all);
                needs(moving, (id, app), &open_there, here, differ, noted)
            }
        };
        let needs: Vec<_> = perhaps_another.into_iter().chain(more).collect();
        let switch = match why {
            Some(_) => "not_known",
            None if !is_known => "no",
            None if known.is_empty() || both.is_empty() || !not_found.is_empty() => "not_known",
            None if !needs.iter().all(|one| flag(one, "/noted")) => "needs_more",
            None => "yes",
        };
        let not_looked_at = not_looked_at(&there, here, open_here, &open_there, &known);
        // What nobody can tell is not said to be the same. One that is only a link is told of nobody.
        same &= not_compared.is_empty() && not_counted.is_empty() && needs.is_empty();
        same &= switch == "yes" && not_looked_at.is_empty() || why == Some(None);
        let why = match why {
            Some(why) => Some(why_not_known(why)),
            None if switch != "not_known" => None,
            None if !not_found.is_empty() => Some(("not_all_were_found", NOT_ALL.0, NOT_ALL.1)),
            None => Some(("nobody_was_looked_at", NOBODY.0, NOBODY.1)),
        };
        let why =
            why.map(|(code, detail, fix)| json!({ "code": code, "detail": detail, "fix": fix }));
        apps.push(json!({
            "app": id.0,
            "name": name,
            "is_here": true,
            "both": both.len(),
            "switch": switch,
            "known_again": again.len(),
            "somebody_else": somebody_else,
            "another": another,
            "none_kept": none,
            "told_already": told,
            "told_another_name": told_another_name,
            "named_otherwise": named_otherwise,
            "not_found_there": not_found,
            "not_looked_at": not_looked_at,
            "not_known_why": why,
            "needs": needs,
            "template": template_of(&templates::all(), id, app).map(|(of, _)| &of.name),
            "other_organizations": here.others.get(name),
            "no_ids_until": no_ids_until,
            "only_here": only_here,
            "only_there": only_there,
            "not_members_yet": not_yet,
            "not_compared": not_compared,
            "not_counted": not_counted,
        }));
    }
    // Whatever was asked about: they left, and are still here.
    let disabled: Vec<_> = members.intersection(&there.disabled).collect();
    same &= disabled.is_empty();
    let mut answer = json!({
        "version": moving.version,
        "apps": apps,
        "disabled_there": disabled,
    });
    if all {
        let not_yet: Vec<_> = there.addresses.difference(&members).collect();
        let known = |address: &&String| {
            there.addresses.contains(*address)
                || there.disabled.contains(*address)
                || there.shared.contains(*address)
        };
        // Whoever joined here meanwhile. It is no difference to mend.
        let only_here: Vec<_> = members.iter().filter(|one| !known(one)).collect();
        let groups = groups(moving, &there, here, &members);
        let mut not_compared = there.not_compared(&moving.people.keys().copied().collect());
        not_compared.extend(shared_among(&members));
        same &= not_yet.is_empty() && groups.is_empty() && not_compared.is_empty();
        let rest = json!({
            "not_members_yet": not_yet,
            "unknown_there": only_here,
            "groups": groups,
            "not_compared": not_compared,
        });
        answer = with(answer, rest);
    }
    let notes = if lacks_ids(&answer) {
        let (detail, fix) = IDS;
        json!([{ "code": "ids_are_not_kept", "detail": detail, "fix": fix }])
    } else {
        json!([])
    };
    with(answer, json!({ "same": same, "notes": notes }))
}

/// Whether some app here would take somebody for somebody new, for whom an id can still be kept.
fn lacks_ids(answer: &Value) -> bool {
    let mut apps = items(answer, "/apps").iter();
    apps.any(|app| !flag(app, "/is_here") || !items(app, "/none_kept").is_empty())
}

/// Who can open the app here or there, and is in no answer of the server: a yes is not about them.
fn not_looked_at(
    there: &There,
    here: &Here,
    open_here: &BTreeSet<String>,
    open_there: &BTreeSet<TheirPerson>,
    known: &BTreeMap<String, String>,
) -> Vec<String> {
    let known_here = known.keys().filter_map(|id| here.people.get(id));
    let mut named: BTreeSet<&str> = known_here.map(String::as_str).collect();
    let mut all = Vec::new();
    // Two members with one address are two people.
    for id in open_here.iter().filter(|id| !known.contains_key(*id)) {
        let address = here.people.get(id).unwrap_or(id);
        named.insert(address);
        all.push(address.clone());
    }
    all.extend(open_there.iter().filter_map(|id| {
        match (there.people.get(id), there.not_found.get(id)) {
            (Some(address), _) => (!named.contains(&**address)).then(|| address.clone()),
            (None, Some((called, _))) => Some(called.clone()),
            (None, None) => Some(id.0.to_string()),
        }
    }));
    all
}

const NOBODY: (&str, &str) = (
    "Nobody was looked at who can open it in both.",
    "Give it to somebody who can open it there as well, and check again.",
);

const NOT_ALL: (&str, &str) = (
    "They can open it here, and came from authentik or have an address that it knows. But nobody who can open it there has that address alone, so they could not be compared.",
    "Give each the address here that they have there by now, on their page in the console. End whoever left, and take the access of whoever is not to have it. Then check again.",
);

/// The code, what is so and what to do. Without a reason it is a mere link, or something else that is not here.
fn why_not_known(why: Option<WhyNoIds>) -> (&'static str, &'static str, &'static str) {
    let code = match why {
        Some(WhyNoIds::Proxy) => "behind_a_proxy",
        Some(WhyNoIds::Saml) => "uses_saml",
        Some(_) => "authentik_fails",
        None => "not_connected",
    };
    let (detail, fix) = why.and_then(WhyNoIds::says).unwrap_or((
        "authentik has it as a mere link, or connects it in a way that Hallkeep has not.",
        "Of a link there is nothing to switch. Otherwise see how the app knows people before you move it.",
    ));
    (code, detail, fix)
}

/// The groups that are not the same, among those who are members here.
fn groups(moving: &Moving, there: &There, here: &Here, members: &BTreeSet<String>) -> Vec<Value> {
    let mut groups = Vec::new();
    for (id, group) in &moving.groups {
        let id = id.0.to_string();
        let in_it = there.named(&group.members);
        let in_it: BTreeSet<_> = in_it.intersection(members).cloned().collect();
        let Some(ours) = here.groups.iter().find(|one| one.external_id == id) else {
            groups.push(
                json!({ "group": group.title, "name": null, "only_here": [], "only_there": in_it }),
            );
            continue;
        };
        let only_here = ours.members.difference(&in_it);
        let only_here: Vec<_> = only_here.filter(|one| members.contains(*one)).collect();
        let only_there: Vec<_> = in_it.difference(&ours.members).collect();
        if !only_here.is_empty() || !only_there.is_empty() {
            groups.push(json!({
                "group": group.title, "name": ours.name, "only_here": only_here, "only_there": only_there,
            }));
        }
    }
    groups
}

/// Of those who can open an app and are known in both, who is in a group on one side only: what is so, and what to do.
/// With all apps the commands stand once below them.
fn differ(groups: &[Value], all: bool) -> Option<(String, String)> {
    // Of one that is not here at all, that is said already.
    let groups = groups.iter().filter(|one| !text(one, "/name").is_empty());
    let (mut told, mut fix) = (Vec::new(), None);
    for group in groups {
        let (here, there) = (text(group, "/name"), text(group, "/group"));
        let (only_here, only_there) = (names(group, "/only_here"), names(group, "/only_there"));
        if let Some(first) = only_there.first() {
            told.push(format!(
                "in {there} there, and not in {here} here: {}",
                some(&only_there)
            ));
            let (group, person) = (plain_or(&here, "NAME"), plain_or(first, "ADDRESS"));
            fix.get_or_insert(format!(
                "hallkeep group add-member {group} --person {person}"
            ));
        }
        if let Some(first) = only_here.first() {
            told.push(format!(
                "in {here} here, and not in {there} there: {}",
                some(&only_here)
            ));
            let (group, person) = (plain_or(&here, "NAME"), plain_or(first, "ADDRESS"));
            fix.get_or_insert(format!(
                "hallkeep group remove-member {group} --person {person}"
            ));
        }
    }
    let how = match fix? {
        _ if all => "The commands are below, with the groups".to_owned(),
        command => format!("Put it right here, such as with \"{command}\", or there"),
    };
    Some((
        format!(
            "An app is told a person's groups, and these are not in the same ones. If it gives rights by one of them, such as to its admins, they lose or gain them: {}",
            told.join("; ")
        ),
        format!("{how}. Then check again. Only if it is meant to be so, give --noted members."),
    ))
}

/// Whom nobody can hold against each other, by why.
fn not_compared(value: &Value) -> Vec<String> {
    let all = items(value, "/not_compared");
    let whys = [
        (
            "no_address_there",
            "They have no address there, so nobody can say who they are here",
        ),
        (
            "several_there_have_the_address",
            "Several there have one address, so nobody can say who of them is meant here",
        ),
        (
            "several_here_have_the_address",
            "Several members here have the address, so nobody can say who of them is meant",
        ),
    ];
    let told = whys.into_iter().filter_map(|(why, told)| {
        let who = all.iter().filter(|one| text(one, "/why") == why);
        let who: Vec<_> = who.map(|one| text(one, "/called")).collect();
        (!who.is_empty()).then(|| format!("{told}: {}", some(&who)))
    });
    told.collect()
}

fn names(value: &Value, at: &str) -> Vec<String> {
    items(value, at).iter().map(|one| text(one, "")).collect()
}

fn words(answer: &Value) -> String {
    let apps = items(answer, "/apps");
    let mut said = vec![format!(
        "{} beside an authentik {}, for {}. Nothing was changed.",
        text(answer, "/organization"),
        text(answer, "/version"),
        many(apps.len(), "app", "apps"),
    )];
    let disabled = names(answer, "/disabled_there");
    if let Some(first) = disabled.first() {
        said.push(format!(
            "Disabled there, and still a member here:\n  {}\n    If they left: hallkeep person end {}",
            some(&disabled),
            plain_or(first, "ADDRESS")
        ));
    }
    let (here, missing): (Vec<_>, Vec<_>) = apps.iter().partition(|app| flag(app, "/is_here"));
    said.extend(here.into_iter().map(app));
    if !missing.is_empty() {
        let missing: Vec<_> = missing.iter().map(|app| text(app, "/app")).collect();
        said.push(format!(
            "Not here yet, or under another short name: {}.",
            some(&missing)
        ));
    }
    let groups = items(answer, "/groups").iter();
    let (missing, groups): (Vec<_>, Vec<_>) =
        groups.partition(|group| text(group, "/name").is_empty());
    if !missing.is_empty() {
        let missing: Vec<_> = missing.iter().map(|one| text(one, "/group")).collect();
        said.push(format!(
            "Groups that are not here: {}.\n  A group is found by its external id, which the files of \"hallkeep import authentik look\" set.",
            some(&missing)
        ));
    }
    if !groups.is_empty() {
        let groups: Vec<_> = groups.into_iter().map(group).collect();
        said.push(format!(
            "Groups that are not the same:\n{}",
            groups.join("\n")
        ));
    }
    let not_yet = names(answer, "/not_members_yet");
    if let Some(first) = not_yet.first() {
        said.push(format!(
            "{} there and not {} here yet:\n  {}\n    hallkeep person invite {}",
            many(not_yet.len(), "person is", "people are"),
            if not_yet.len() == 1 {
                "a member"
            } else {
                "members"
            },
            some(&not_yet),
            plain_or(first, "ADDRESS")
        ));
    }
    let not_known = not_compared(answer);
    if !not_known.is_empty() {
        said.push(format!(
            "Not compared:\n  {}\n    Give each an address of their own, and check again.",
            not_known.join("\n  ")
        ));
    }
    let unknown = names(answer, "/unknown_there");
    if !unknown.is_empty() {
        said.push(format!(
            "Members here whom that authentik does not know, which is right if they joined meanwhile:\n  {}",
            some(&unknown)
        ));
    }
    if flag(answer, "/same") {
        said.push("There is no difference.".to_owned());
    } else if is_open(answer) {
        said.push(
            "No difference was found, but not all could be compared: what is said above can hide one."
                .to_owned(),
        );
    }
    if lacks_ids(answer) {
        let (detail, fix) = IDS;
        said.push(format!("{detail}\n  {fix}"));
    }
    said.join("\n\n")
}

/// Whether all that keeps the two from being the same is what could not be compared.
fn is_open(answer: &Value) -> bool {
    let none = |value: &Value, at: &[&str]| at.iter().all(|at| items(value, at).is_empty());
    none(answer, &["/disabled_there", "/not_members_yet", "/groups"])
        && items(answer, "/apps").iter().all(|app| {
            text(app, "/switch") != "no"
                && none(
                    app,
                    &["/only_here", "/only_there", "/not_members_yet", "/needs"],
                )
        })
}

fn app(app: &Value) -> String {
    let name = text(app, "/name");
    let both = text(app, "/both");
    let people = if both == "1" { "person" } else { "people" };
    let mut said = format!("{name}: {both} {people} can open it in both.");
    said.push_str(&format!("\n  {}", whether_to_switch(app)));
    let not_looked_at = names(app, "/not_looked_at");
    // Where nobody was looked at, that is said already.
    if !not_looked_at.is_empty() && text(app, "/switch") != "not_known" {
        said.push_str(&format!(
            "\n  Not looked at, so this says nothing of {} who can open it here or there: {}",
            many(not_looked_at.len(), "other person", "others"),
            some(&not_looked_at)
        ));
    }
    let others = text(app, "/other_organizations");
    if !matches!(&*others, "" | "0") {
        said.push_str(&format!(
            "\n  It is open to other organizations too ({others}), and this says nothing of the people there. Whoever opened it only through one of them, also somebody who is a member here, can be known to it by another id already, and that cannot be seen from here. Ask those organizations, or look in the app, before you switch it."
        ));
    }
    let only_here = items(app, "/only_here");
    for (why, told) in [
        ("disabled_there", "Here, and disabled there"),
        ("not_open_there", "Here, and authentik says no to them"),
        ("unknown_there", "Here, and not known there"),
        (
            "several_have_the_address",
            "Here, and several there have the address",
        ),
    ] {
        let who = only_here.iter().filter(|one| text(one, "/why") == why);
        let who: Vec<_> = who.map(|one| text(one, "/address")).collect();
        if !who.is_empty() {
            said.push_str(&format!("\n  {told}: {}", some(&who)));
        }
    }
    if !only_here.is_empty() {
        said.push_str(&format!(
            "\n    By which access they can: hallkeep access who {} --opens true",
            plain_or(&name, "NAME")
        ));
    }
    let only_there = names(app, "/only_there");
    if let Some(first) = only_there.first() {
        said.push_str(&format!(
            "\n  There, and not here: {}\n    Why not: hallkeep explain --person {} --app {}",
            some(&only_there),
            plain_or(first, "ADDRESS"),
            plain_or(&name, "NAME")
        ));
    }
    let not_yet = names(app, "/not_members_yet");
    if let Some(first) = not_yet.first() {
        said.push_str(&format!(
            "\n  There, and not a member here yet: {}\n    hallkeep person invite {}",
            some(&not_yet),
            plain_or(first, "ADDRESS")
        ));
    }
    for not_known in not_compared(app) {
        said.push_str(&format!("\n  Not compared. {not_known}"));
    }
    if !items(app, "/not_counted").is_empty() {
        said.push_str(&format!(
            "\n  authentik's answer on who can open it does not count this: {}.",
            joined(app, "/not_counted", "")
        ));
    }
    said
}

const ELSE: &str = "What else some apps need before they let anybody in again is in docs/moving, under \"What each app needs\".";

/// An app with a name of its own is none that a template knows, and can be one of those all the same.
fn unless_known(app: &Value) -> String {
    match text(app, "/template").is_empty() {
        true => format!("\n    By its name there it is no app that we know. {ELSE}"),
        false => String::new(),
    }
}

/// Whether it may be another app, and nobody has said that it is the same.
fn is_perhaps_another(app: &Value) -> Option<&Value> {
    let mut needs = items(app, "/needs").iter();
    needs.find(|one| text(one, "/code") == Noted::SameApp.as_str() && !flag(one, "/noted"))
}

/// That comes first wherever something else is in the way too: what to do about that hangs on it.
fn whether_to_switch(app: &Value) -> String {
    let said = whether_as_one(app);
    match is_perhaps_another(app) {
        Some(one) if text(app, "/switch") != "needs_more" => format!(
            "{} {} If it is the same app, go by this:\n  {said}",
            text(one, "/detail"),
            text(one, "/fix")
        ),
        _ => said,
    }
}

/// The answer to what the command is asked for, with whom it is about and what to do for them.
fn whether_as_one(app: &Value) -> String {
    let again = text(app, "/known_again");
    let everybody = match &*again {
        "1" => "the 1 person".to_owned(),
        all => format!("all {all} people"),
    };
    let needs = items(app, "/needs");
    // That it is one app is for no day of the switch: whoever said so reads that they did.
    let is_same_app = |one: &&Value| text(one, "/code") == Noted::SameApp.as_str();
    let said_same = needs
        .iter()
        .find(|one| is_same_app(one) && flag(one, "/noted"));
    let said_same = said_same.map_or_else(String::new, |one| format!(" {}", text(one, "/detail")));
    let others = needs.iter().filter(|one| !is_same_app(one));
    let listed = needs
        .iter()
        .filter(|one| !is_same_app(one) || !flag(one, "/noted"));
    let listed = listed.map(|one| {
        format!(
            "\n    {}\n      {}",
            text(one, "/detail"),
            text(one, "/fix")
        )
    });
    let listed: String = listed.collect();
    if text(app, "/switch") == "needs_more" {
        // Who is in a group is seen here, so nobody is led past it.
        let codes = others.map(|one| text(one, "/code"));
        let codes = codes.filter(|code| code != Noted::Members.as_str());
        let open: String = codes.map(|code| format!(" --noted {code}")).collect();
        let asks = is_perhaps_another(app).is_some();
        // Only what they said themselves is in a line to copy.
        let before = match said_same.is_empty() {
            true => String::new(),
            false => " --noted same-app".to_owned(),
        };
        let more = match open.is_empty() {
            true => String::new(),
            false => format!(
                "\n    Nothing here can see whether the new settings are in the app. Once you have noted what they need, check again with{before}{open}."
            ),
        };
        let more = match (asks, open.is_empty()) {
            (false, _) => more,
            (true, true) => {
                "\n    Only if you know that it is one app, check again with --noted same-app."
                    .to_owned()
            }
            (true, false) => {
                format!(
                    "{more}\n    Only if you know that it is one app, give --noted same-app too."
                )
            }
        };
        let more = format!("{more}{}", unless_known(app));
        return format!(
            "Do not switch this app with the three settings alone. Of {everybody} looked at it is told the same id and sign-in name from here as from authentik.{said_same} This has to be right too on the day of the switch:{listed}{more}"
        );
    }
    if may_be_switched(app) {
        let more = if listed.is_empty() {
            format!("{said_same} {ELSE}")
        } else {
            let more = unless_known(app);
            format!("{said_same} You noted this for the day of the switch:{listed}{more}\n   ")
        };
        return format!(
            "As to whom it takes people for, it can be switched: of {everybody} looked at, it is told the same id and sign-in name from here as from authentik. That is all that was compared.{more} An app that finds people by their address is told none from here until they have said that it is theirs."
        );
    }
    let why = text(app, "/not_known_why/detail");
    let not_found = names(app, "/not_found_there");
    if !not_found.is_empty() && text(app, "/switch") == "not_known" {
        let fix = text(app, "/not_known_why/fix");
        return format!(
            "Do not switch this app yet. Nobody can say whether it would know these again: {}\n    {why}\n    {fix}",
            some(&not_found)
        );
    }
    if !why.is_empty() && not_found.is_empty() {
        let fix = text(app, "/not_known_why/fix");
        return format!(
            "Whether it can be switched is not known: nobody can say here whether it would know people again. {why}\n    {fix}"
        );
    }
    let mut said = "Do not switch this app. It would take people for somebody else:".to_owned();
    for (at, told, fix) in [
        (
            "/somebody_else",
            "They came from authentik as somebody else than has their address there today, so they cannot be compared",
            "Give each the address here that they have there by now, on their page in the console, and check again.",
        ),
        (
            "/none_kept",
            "None is kept",
            "Give \"hallkeep import authentik people\" with the same --move once more: that keeps them, within the day of the owner's yes. After it the command without --move makes a new page, which says of whom it can be put right. Let nobody open the app from here before.",
        ),
        (
            "/another",
            "Another id or sign-in name is kept than authentik tells it today",
            "\"hallkeep import authentik people\" makes a new page, which says of whom it can be put right. Let nobody open the app from here before.",
        ),
        (
            "/told_already",
            "The app was told of them from here already, and not what authentik tells it today. That stays for as long as the app does",
            "Add the app anew, which costs its client id and secret: \"hallkeep app remove NAME --for-good\", then plan and apply its file, then \"hallkeep import authentik people\" with --move again. docs/moving says more, under \"An app that was told of somebody too early\".",
        ),
        (
            "/told_another_name",
            "The app was told of them from here already, with another sign-in name than they have there by now. It keeps their things under that one, and to add the app anew does not change it",
            "Give them that name again there: \"hallkeep import authentik people\" makes a new page, which names it. Or leave the app with authentik.",
        ),
        (
            "/named_otherwise",
            "A mapping in authentik tells the app another sign-in name than the one that they sign in with there, and from here it is told that one",
            "A new page does not put this right. See in the app whether it knows people by that name. If it does, leave it with authentik.",
        ),
        ("/not_found_there", NOT_ALL.0, NOT_ALL.1),
    ] {
        let who = names(app, at);
        if !who.is_empty() {
            let fix = fix.replace("NAME", &plain_or(&text(app, "/name"), "NAME"));
            said.push_str(&format!("\n    {told}: {}\n      {fix}", some(&who)));
            let until = time(app, "/no_ids_until");
            if at == "/none_kept" && !until.is_empty() {
                said.push_str(&format!(
                    "\n      None is kept before {until}: the app was open to another organization a short while ago."
                ));
            }
        }
    }
    said.push_str(&format!("\n    It would know {again} again."));
    said
}

fn group(group: &Value) -> String {
    let name = text(group, "/name");
    let mut said = format!("  {name}");
    let (only_here, only_there) = (names(group, "/only_here"), names(group, "/only_there"));
    if let Some(first) = only_here.first() {
        said.push_str(&format!(
            "\n    In it here, and not there: {}\n      hallkeep group remove-member {} --person {}",
            some(&only_here),
            plain_or(&name, "NAME"),
            plain_or(first, "ADDRESS")
        ));
    }
    if let Some(first) = only_there.first() {
        said.push_str(&format!(
            "\n    In it there, and not here: {}\n      hallkeep group add-member {} --person {}",
            some(&only_there),
            plain_or(&name, "NAME"),
            plain_or(first, "ADDRESS")
        ));
    }
    said
}

#[cfg(test)]
mod tests;

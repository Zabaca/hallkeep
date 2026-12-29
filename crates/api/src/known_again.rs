//! Whether an app would know people again who come from here, before it is switched to Hallkeep (ticket 36).

use axum::http::Method;
use hallkeep_core::{AppId, AskedAgain, MembershipId, Permission, Thing, ToldThere};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, each, object, text, wrong};
use crate::groups::PEOPLE;
use crate::problem::Problem;
use crate::route::{Answer, Call, Route, an_id};

const MOST: usize = 100;
/// An id has at most 255 of them where one is kept. A longer one is only never the same.
const LONGEST: usize = 1000;
/// For ids and names as long as other login servers make them.
const LONGEST_BODY: usize = 512 * 1024;

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::POST,
            "/apps/{app}/people/known-again",
            "are_known_again",
            "Says whether an app would know people again who come from here, by what another login server tells it of them. Nothing is changed.",
            Permission::ManageApps,
            Shape::of::<AreKnownAgain>(),
            known_again,
        )
        .more("Ask it before you switch an app from that login server to Hallkeep. \"hallkeep import authentik check\" does, for each who can open the app. What is kept is not told, only whether it is the same. Whoever opened the app through another organization alone gets the same answer as if they had not, because who belongs to that one is not told here. So where the app is open to others too, ask them, or look in the app.")
        .takes::<ToldThereOfAll>()
        .longest(LONGEST_BODY),
    ]
}

/// What the other login server tells the app of people today.
#[derive(ToSchema)]
#[schema(as = ToldThere, example = json!({ "people": [{ "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e", "person_there": "c0a8d1f4-2f0b-4f7e-8d55-1b6f0e9a7c32", "id": "5a8f0c1e-7d7b-4c52-9a0e-3f1d2c4b5a69", "sign_in_name": "robin" }] }))]
#[allow(dead_code, reason = "it describes what `known_again` reads")]
pub struct ToldThereOfAll {
    /// Up to 100 people. Ask again for more.
    #[schema(max_items = 100)]
    people: Vec<ToldThereOf>,
}

#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what `known_again` reads")]
pub struct ToldThereOf {
    /// Their id, from "people".
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    person: Uuid,
    /// The id that the other login server itself has for whoever has their address there. Of an authentik it is the
    /// `uuid`. Without this and `id` it is only said whether they came from there.
    #[schema(
        max_length = 1000,
        nullable = false,
        example = "c0a8d1f4-2f0b-4f7e-8d55-1b6f0e9a7c32"
    )]
    person_there: Option<String>,
    /// The id by which the app knows them there (`sub`). It goes with `person_there`.
    #[schema(
        max_length = 1000,
        nullable = false,
        example = "5a8f0c1e-7d7b-4c52-9a0e-3f1d2c4b5a69"
    )]
    id: Option<String>,
    /// The sign-in name that the app is told there (`preferred_username`), if it is told one.
    #[schema(max_length = 1000, nullable = false, example = "robin")]
    sign_in_name: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct AreKnownAgain {
    /// In the order in which they were sent.
    people: Vec<IsKnownAgain>,
    /// Until when no id can be kept for this app, since it was open to another organization within the last day.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    no_ids_until: Option<OffsetDateTime>,
    /// Whether no id of another login server is kept for anybody at this app, and nobody opened it yet as a member
    /// of this organization. An app that comes from there would then take everybody for somebody new.
    #[schema(example = false)]
    is_untouched: bool,
}

#[derive(Serialize, ToSchema)]
pub struct IsKnownAgain {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    person: Uuid,
    /// `same`: the app is told the same from here. `another`: another one is kept for them. `none_kept`: none
    /// is kept yet. `told_already`: the app was told another through this organization already, and that stays.
    /// `somebody_else`: they came from there as somebody else than has their address there now. With all but the first the app would take them for somebody else. Of whoever was sent
    /// alone: `from_there`, they came from there, or `only_here`, they did not.
    #[schema(example = "same")]
    known: &'static str,
}

fn told(value: &Value) -> Read<String> {
    let told = text(value)?;
    if told.is_empty() || told.contains('\0') || told.chars().count() > LONGEST {
        return wrong(
            format!("This has to be 1 to {LONGEST} characters."),
            "Give it just as the app is told it.",
        );
    }
    Ok(told.to_owned())
}

fn asked(one: &mut Fields) -> Option<AskedAgain> {
    let person = one.need("person", "\"0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e\"", |id| {
        an_id(id, MembershipId::from_uuid, PEOPLE)
    });
    let is_told = ["person_there", "id", "sign_in_name"].map(|name| one.has(name));
    if is_told == [false; 3] {
        let there = None;
        return Some(AskedAgain {
            person: person?,
            there,
        });
    }
    let such_as = "\"c0a8d1f4-2f0b-4f7e-8d55-1b6f0e9a7c32\"";
    let person_there = one.need("person_there", such_as, told);
    let id = one.need("id", "\"5a8f0c1e-7d7b-4c52-9a0e-3f1d2c4b5a69\"", told);
    let sign_in_name = one.may("sign_in_name", told);
    Some(AskedAgain {
        person: person?,
        there: Some(ToldThere {
            person_there: person_there?,
            id: id?,
            sign_in_name,
        }),
    })
}

async fn known_again<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = call.reference("app", AppId::from_uuid, Thing::App)?;
    let mut body = std::mem::take(&mut call.body);
    let such_as = "[{\"person\": \"0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e\", \"person_there\": \"c0a8d1f4-2f0b-4f7e-8d55-1b6f0e9a7c32\", \"id\": \"5a8f0c1e-7d7b-4c52-9a0e-3f1d2c4b5a69\"}]";
    let people = body.need("people", such_as, |value| {
        each(
            value,
            MOST,
            "Ask for the rest of them after these.",
            |one| object(one, asked),
        )
    });
    let people = body.done(people)?;
    let known = call.storage.known_again(&call.by, &app, &people).await;
    let known = known.map_err(failed)?;
    let (no_ids_until, is_untouched) = (known.no_ids_until, known.is_untouched);
    let known = people.iter().zip(known.each);
    let each = known.map(|(one, known)| IsKnownAgain {
        person: one.person.as_uuid(),
        known: known.as_str(),
    });
    Ok(Answer::of(&AreKnownAgain {
        people: each.collect(),
        no_ids_until,
        is_untouched,
    }))
}

//! The domains that an organization shows to be its own by a record in DNS (ticket 42g).

use axum::http::Method;
use hallkeep_core::{
    DomainFailure, DomainName, Found, MOST_DOMAINS, NotAnswered, OwnDomain, Permission, Thing,
    record_value,
};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, text, wrong};
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Route};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "own_domain",
    "A domain that the organization added, as it stands in `GET .../domains`.",
)];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/domains",
            "list_domains",
            "Lists the domains that the organization added, and what was found at each.",
            Permission::Read,
            Shape::of::<DomainsShown>(),
            list,
        ),
        Route::inside(
            Method::POST,
            "/domains",
            "add_domain",
            "Adds a domain, and answers with the record that has to stand in its DNS.",
            Permission::ChangeOrganization,
            Shape::of::<DomainShown>(),
            add,
        )
        .more("Set a TXT record with this name and value where the domain's DNS is kept, then \"POST .../domains/{own_domain}/check\". The value names this server: whoever sets the record has to see that it is the address where they are signed in. A domain that anybody can have an address at is refused. An organization has at most 10.")
        .takes::<DomainToAdd>(),
        Route::inside(
            Method::POST,
            "/domains/{own_domain}/check",
            "check_domain",
            "Looks for the record of a domain now.",
            Permission::ChangeOrganization,
            Shape::of::<DomainShown>(),
            check,
        )
        .more("Hallkeep asks the name servers of the machine that it runs on, which takes 5 seconds at most. \"found\" says what was there. A change in DNS can take a while to be seen. One domain is looked at once a minute, and an organization has 30 looks and one more every two minutes. Hallkeep also looks once a day by itself, and again after an hour where no answer came. A domain counts as proven while its record was seen in the last three days."),
        Route::inside(
            Method::POST,
            "/domains/{own_domain}/joining",
            "let_join_by_domain",
            "Lets people with an address at a proven domain join without being invited.",
            Permission::ChangeOrganization,
            Shape::of::<DomainShown>(),
            let_join,
        )
        .more("Whoever can receive a letter at an address there can then join, also former staff whose address still works. It counts only while the domain stays proven. It matters where the organization is a customer of an app that takes people who sign up: whoever signs up there with such an address joins this organization, or, where each makes an organization of their own, is offered it beside making one. Nobody is asked for a yes. It opens no sign-up, and the app's own domains and limits hold. Whoever was ended here stays out. Whoever is signed in needs a sign-in from the last minutes, and an agent's request waits until a person allows it."),
        Route::inside(
            Method::DELETE,
            "/domains/{own_domain}/joining",
            "stop_join_by_domain",
            "Lets nobody join by a domain any more.",
            Permission::ChangeOrganization,
            Shape::of::<DomainShown>(),
            stop_join,
        )
        .more("Whoever joined by it stays."),
        Route::inside(
            Method::DELETE,
            "/domains/{own_domain}",
            "remove_domain",
            "Removes a domain, and answers with what it was.",
            Permission::ChangeOrganization,
            Shape::of::<DomainShown>(),
            remove,
        ),
    ]
}

/// A domain to add.
#[derive(ToSchema)]
#[schema(example = json!({ "domain": "lakeside.example" }))]
#[allow(dead_code, reason = "it describes what `add` reads")]
pub struct DomainToAdd {
    /// The domain alone, as it stands behind the @ of an address. Its records are at this very name, and
    /// a domain under it is not meant by it.
    #[schema(max_length = 253)]
    domain: String,
}

/// The record that has to stand in the domain's DNS.
#[derive(Serialize, ToSchema)]
#[schema(as = DomainRecord)]
pub struct RecordShown {
    /// The name of the TXT record.
    #[schema(example = "_hallkeep.lakeside.example")]
    name: String,
    /// Its value, which names this server: set it only where that is the address at which you are signed in. It is
    /// no secret, and stands in DNS for anybody to read.
    #[schema(example = "hallkeep-domain=id.northwind.example/00000000000000000000000000000000")]
    value: String,
}

/// What a look found at the name of the record.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = DomainFound)]
pub enum FoundShown {
    /// The record with the value.
    Here,
    /// No TXT record.
    NoRecord,
    /// TXT records, none with the value.
    OtherValues,
    /// The name servers did not answer, or with a fault. It says nothing of the record.
    NoAnswer,
}

/// A domain of the organization.
#[derive(Serialize, ToSchema)]
#[schema(as = Domain)]
pub struct DomainShown {
    #[schema(example = "lakeside.example")]
    domain: String,
    record: RecordShown,
    /// Whether people with an address there can join without being invited. It counts only while the domain is
    /// proven.
    #[schema(example = false)]
    joins: bool,
    /// Whether the record was seen in the last three days.
    #[schema(example = true)]
    proven: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T12:00:00Z")]
    added_at: OffsetDateTime,
    /// When it was asked about last. Null when it never was.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-11T12:00:00Z")]
    looked_at: Option<OffsetDateTime>,
    /// What the last look that came to its end found. Null until one has. A domain stays "proven" for three days
    /// after its record was last there, whatever this says.
    #[schema(required = true)]
    found: Option<FoundShown>,
    /// When the record was last there. Null when it never was.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-11T12:00:00Z")]
    seen_at: Option<OffsetDateTime>,
}

impl DomainShown {
    fn of(one: OwnDomain, now: OffsetDateTime) -> Self {
        Self {
            proven: one.is_proven(now),
            record: RecordShown {
                name: one.domain.record(),
                value: one.value,
            },
            domain: one.domain.to_string(),
            joins: one.joins,
            added_at: one.added_at,
            looked_at: one.looked_at,
            found: one.found.map(|found| match found {
                Found::Here => FoundShown::Here,
                Found::NoRecord => FoundShown::NoRecord,
                Found::OtherValues => FoundShown::OtherValues,
                Found::NoAnswer => FoundShown::NoAnswer,
            }),
            seen_at: one.seen_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = Domains)]
pub struct DomainsShown {
    items: Vec<DomainShown>,
}

impl From<DomainFailure> for Problem {
    fn from(why: DomainFailure) -> Self {
        let wait = |code, detail: &str, seconds| Self {
            retry_after: Some(seconds),
            ..Self::new(code, detail, "Wait, then look again.")
        };
        match why {
            DomainFailure::NotADomain => Self::new(
                Code::ValueWrong,
                "This is not a domain.",
                "Give the domain alone, such as lakeside.example.",
            ),
            DomainFailure::ForAnybody => Self::new(
                Code::DomainForAnybody,
                "Anybody can have an address at this domain, so it shows nothing about who somebody works for. It was not added.",
                "Add a domain that only your organization gives addresses at.",
            ),
            DomainFailure::HasIt => Self::new(
                Code::DomainAddedBefore,
                "The organization has this domain already. Nothing was changed.",
                "\"GET /api/v1/organizations/{organization}/domains\" has its record.",
            ),
            DomainFailure::TooMany => Self::new(
                Code::TooManyDomains,
                format!(
                    "The organization has {MOST_DOMAINS} domains, which is the most there can be. It was not added."
                ),
                "Remove one that is not used.",
            ),
            DomainFailure::LookedJustNow => wait(
                Code::DomainLookedJustNow,
                "This domain was looked at within the last minute. Nothing was asked.",
                60,
            ),
            DomainFailure::NotProven => Self::new(
                Code::DomainNotProven,
                "The record of this domain was not seen in the last three days, so nobody can join by it. Nothing was changed.",
                "Set the record, then \"POST /api/v1/organizations/{organization}/domains/{own_domain}/check\".",
            ),
            DomainFailure::LookedOften => wait(
                Code::DomainLookedOften,
                "The organization has had its domains looked at too often. Nothing was asked.",
                120,
            ),
        }
    }
}

/// The domain that the address names.
fn named<S>(call: &Call<S>) -> Result<DomainName, Problem> {
    DomainName::of(call.name("own_domain")).ok_or_else(|| Problem::not_found(Thing::Domain))
}

async fn list<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let all = call.storage.domains(&call.by).await.map_err(failed)?;
    let items = all.into_iter().map(|one| DomainShown::of(one, call.now));
    Ok(Answer::of(&DomainsShown {
        items: items.collect(),
    }))
}

fn a_domain(value: &Value) -> Read<DomainName> {
    DomainName::of(text(value)?).map_or_else(
        || {
            wrong(
                "This is not a domain.",
                "Give the domain alone, such as lakeside.example, without an @ or https://.",
            )
        },
        Ok,
    )
}

async fn add<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let domain = body.need("domain", "\"lakeside.example\"", a_domain);
    let domain = body.done(domain)?;
    if call.records.is_for_anybody(&domain) {
        return Err(DomainFailure::ForAnybody.into());
    }
    // It is no secret. It only has to differ from what any other organization is given.
    let value = record_value(&call.issuer, Uuid::now_v7().as_u128());
    let added = call
        .storage
        .add_domain(&call.by, &domain, &value, call.now)
        .await;
    Ok(Answer::of(&DomainShown::of(
        added.map_err(failed)?,
        call.now,
    )))
}

async fn let_join<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    // The lists of domains that anybody can have an address at can have grown since it was added.
    if call.records.is_for_anybody(&named(&call)?) {
        return Err(DomainFailure::ForAnybody.into());
    }
    set_joins(call, true).await
}

async fn stop_join<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    set_joins(call, false).await
}

async fn set_joins<S: Storage>(call: Call<S>, joins: bool) -> Result<Answer, Problem> {
    let domain = named(&call)?;
    let changed = call
        .storage
        .set_joins(&call.by, &domain, joins, call.now)
        .await;
    Ok(Answer::of(&DomainShown::of(
        changed.map_err(failed)?,
        call.now,
    )))
}

async fn check<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let domain = named(&call)?;
    let begun = call.storage.begin_look(&call.by, &domain, call.now).await;
    let begun = begun.map_err(failed)?;
    // Nothing of the database is held while the name servers are asked.
    let texts = call.records.texts(&domain.record()).await;
    let found = Found::among(texts.as_deref().map_err(|_| NotAnswered), &begun.value);
    let is = call
        .storage
        .looked(&call.by, &domain, &begun.value, found, call.now)
        .await;
    Ok(Answer::of(&DomainShown::of(is.map_err(failed)?, call.now)))
}

async fn remove<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let domain = named(&call)?;
    let removed = call.storage.remove_domain(&call.by, &domain).await;
    Ok(Answer::of(&DomainShown::of(
        removed.map_err(failed)?,
        call.now,
    )))
}

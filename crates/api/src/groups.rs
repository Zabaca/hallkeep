//! Groups, and who is in them.

use axum::http::Method;
use hallkeep_core::{
    Group, GroupChange, GroupId, Made, MemberFilter, MembershipId, NewGroup, Permission, Pointed,
    Ref, Thing,
};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::description::Shape;
use crate::people::{Person, listed};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route, SEARCH, an_id, page, page_by_name, search};
use crate::shown::List;
use crate::{Storage, rules};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/groups",
            "list_groups",
            "Lists the groups.",
            Permission::Read,
            Shape::list_of::<GroupShown>(),
            list,
        )
        .lists(&[SEARCH]),
        Route::inside(
            Method::POST,
            "/groups",
            "add_group",
            "Adds a group with nobody in it.",
            Permission::ManageGroups,
            Shape::of::<GroupShown>(),
            add,
        )
        .takes::<GroupToAdd>()
        .creates()
        .tells_version(),
        Route::inside(
            Method::GET,
            "/groups/{group}",
            "get_group",
            "Shows one group.",
            Permission::Read,
            Shape::of::<GroupToShow>(),
            show,
        )
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/groups/{group}",
            "change_group",
            "Changes what is sent of a group, and leaves the rest as it is.",
            Permission::ManageGroups,
            Shape::of::<GroupToShow>(),
            change,
        )
        .more("Apps that read the groups of a person are told the short name, from the next sign-in on.")
        .takes::<GroupToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::DELETE,
            "/groups/{group}",
            "remove_group",
            "Removes a group, and with it the access that was given to it.",
            Permission::ManageGroups,
            Shape::of::<GroupShown>(),
            remove,
        )
        .more("Its members lose the apps that they had through this group alone. The answer is the group as it was."),
        Route::inside(
            Method::GET,
            "/groups/{group}/members",
            "list_group_members",
            "Lists who is in a group.",
            Permission::Read,
            Shape::sorted_list_of::<Person>(),
            members,
        )
        .lists(&[]),
        Route::inside(
            Method::POST,
            "/groups/{group}/members",
            "add_group_member",
            "Puts a person in a group, which gives them the access that the group has.",
            Permission::ManageGroups,
            Shape::of::<Person>(),
            add_member,
        )
        .takes::<MemberToAdd>(),
        Route::inside(
            Method::DELETE,
            "/groups/{group}/members/{person}",
            "remove_group_member",
            "Takes a person out of a group, which takes the access they had through it.",
            Permission::ManageGroups,
            Shape::of::<Person>(),
            remove_member,
        )
        .more("The answer is the person as they are now."),
    ]
}

/// A group.
#[derive(Serialize, ToSchema)]
#[schema(as = Group)]
pub struct GroupShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "staff")]
    name: String,
    #[schema(example = "Staff")]
    title: String,
    /// What another system calls it.
    #[schema(required = true, example = json!(null))]
    external_id: Option<String>,
    /// Goes up with each change of these. Who is in the group does not count.
    #[schema(example = 3)]
    version: i64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
}

/// A group, with the configuration file that it comes from.
#[derive(Serialize, ToSchema)]
pub struct GroupToShow {
    #[serde(flatten)]
    group: GroupShown,
    /// The configuration file that sets this. Null when none does.
    #[schema(required = true, example = "hallkeep.toml")]
    set_by_file: Option<String>,
}

impl From<Group> for GroupShown {
    fn from(group: Group) -> Self {
        Self {
            id: group.id.as_uuid(),
            name: group.name,
            title: group.title,
            external_id: group.external_id,
            version: group.version,
            created_at: group.created_at,
        }
    }
}

/// A group to add.
#[derive(ToSchema)]
#[schema(example = json!({ "name": "staff", "title": "Staff" }))]
#[allow(dead_code, reason = "it describes what `add` reads")]
pub struct GroupToAdd {
    /// Unique among the groups, for addresses, files and commands: small letters, digits and
    /// hyphens.
    #[schema(max_length = 63, pattern = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$")]
    name: String,
    /// What people read. Without it, the name.
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    /// What another system calls it, if one keeps the groups. No two groups have the same.
    #[schema(max_length = 200, nullable = false)]
    external_id: Option<String>,
}

/// What to change of a group.
#[derive(ToSchema)]
#[schema(example = json!({ "title": "Everyone who works here" }))]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct GroupToChange {
    /// Files, commands and apps that use the old name no longer find it.
    #[schema(
        max_length = 63,
        pattern = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$",
        nullable = false
    )]
    name: Option<String>,
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    /// Null takes it away.
    #[schema(max_length = 200)]
    external_id: Option<String>,
}

/// Someone to put in a group.
#[derive(ToSchema)]
#[schema(example = json!({ "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e" }))]
#[allow(dead_code, reason = "it describes what `add_member` reads")]
pub struct MemberToAdd {
    /// The person's id, from the list of people.
    person: Uuid,
}

fn wanted<S>(call: &Call<S>) -> Result<Ref<GroupId>, Problem> {
    call.reference("group", GroupId::from_uuid, Thing::Group)
}

fn person<S>(call: &Call<S>) -> Result<MembershipId, Problem> {
    call.id("person", MembershipId::from_uuid, Thing::Person)
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page(&mut call.query, GroupId::from_uuid);
    let search = search(&mut call.query);
    call.query.done(Some(()))?;
    let groups = call.storage.groups(&call.by, search.as_ref(), page).await;
    let groups = groups.map_err(failed)?;
    let groups = List::of(groups, |one| one.id.as_uuid(), GroupShown::from);
    Ok(Answer::of(&groups))
}

async fn add<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let name = body.need("name", "\"staff\"", rules::name);
    let title = body.may("title", rules::title);
    let external_id = body.may("external_id", rules::outside_id);
    let new = name.map(|name| NewGroup {
        title: title.unwrap_or_else(|| name.clone()),
        name,
        external_id,
    });
    let new = body.done(new)?;
    let once = call.once.take();
    let made = call
        .storage
        .add_group(&call.by, &new, once.as_ref(), call.now);
    let made = match made.await.map_err(failed) {
        Ok(made) => made,
        Err(taken) if taken.code == Code::NameTaken => {
            return Err(there(&call, &new.name).await.unwrap_or(taken));
        }
        Err(other) => return Err(other),
    };
    let before = matches!(made, Made::Before(_));
    let group = GroupShown::from(made.into_inner());
    Ok(Answer::made(&group, before).at_version(group.version))
}

/// Names the group that has the name, so that whoever asked can go to it. None where it cannot be
/// read any more.
async fn there<S: Storage>(call: &Call<S>, name: &str) -> Option<Problem> {
    let name = Ref::Name(name.to_owned());
    let group = call.storage.group(&call.by, &name).await.ok()?;
    let fault = Fault::new(
        "name",
        Code::NameTaken,
        format!("There is a group called {} already.", group.name),
        "Use that one, or choose another name.",
    );
    Some(fault.as_problem())
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let group = call.storage.group(&call.by, &wanted(&call)?).await;
    let group = group.map_err(failed)?;
    let what = Pointed::Group(Ref::Id(group.id));
    let shown = GroupToShow {
        set_by_file: call.storage.set_by(&call.by, &what).await.map_err(failed)?,
        group: group.into(),
    };
    Ok(Answer::of(&shown).at_version(shown.group.version))
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let change = GroupChange {
        name: body.may("name", rules::name),
        title: body.may("title", rules::title),
        external_id: body.may_end("external_id", rules::outside_id),
    };
    body.done(Some(()))?;
    // Asked before, so that a change that was done is not answered with an error.
    let what = Pointed::Group(wanted.clone());
    let set_by_file = call.storage.set_by(&call.by, &what).await;
    let set_by_file = set_by_file.map_err(failed)?;
    let group = call
        .storage
        .change_group(&call.by, &wanted, call.version, &change)
        .await;
    let group = GroupToShow {
        group: group.map_err(failed)?.into(),
        set_by_file,
    };
    Ok(Answer::of(&group).at_version(group.group.version))
}

async fn remove<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let group = call.storage.remove_group(&call.by, &wanted(&call)?).await;
    Ok(Answer::of(&GroupShown::from(group.map_err(failed)?)))
}

async fn members<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page_by_name(&mut call.query);
    std::mem::take(&mut call.query).done(Some(()))?;
    let group = call.storage.group(&call.by, &wanted(&call)?).await;
    let filter = MemberFilter {
        group: Some(group.map_err(failed)?.id),
        ..MemberFilter::default()
    };
    let people = call.storage.people(&call.by, &filter, &page).await;
    Ok(listed(people.map_err(failed)?))
}

async fn add_member<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let group = wanted(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let such_as = "\"0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e\"";
    let person = body.need("person", such_as, |value| {
        an_id(value, MembershipId::from_uuid, PEOPLE)
    });
    let person = body.done(person)?;
    let person = call.storage.add_to_group(&call.by, &group, person).await;
    let person = person.map_err(|error| match failed(error) {
        wrong if wrong.code == crate::Code::PersonNotFound => wrong.at("person"),
        other => other,
    })?;
    Ok(Answer::of(&Person::from(person)))
}

/// Where to find the id of a person.
pub const PEOPLE: &str = "\"GET /api/v1/organizations/{organization}/people\", which can also find them by their address";

async fn remove_member<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let (group, person) = (wanted(&call)?, person(&call)?);
    let person = call.storage.remove_from_group(&call.by, &group, person);
    let person = person.await.map_err(failed)?;
    Ok(Answer::of(&Person::from(person)))
}

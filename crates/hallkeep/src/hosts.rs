//! `hallkeep free-host`: takes the host of an app from the organization that has it. An organization can
//! put a front check at any host, also at one that is another's, and only whoever runs the installation
//! can see who has it and decide between them.

use hallkeep_core::{Acting, HOST_KEPT_FOR, HostHolder, Mention, OrganizationId};
use hallkeep_store::Store;
use time::OffsetDateTime;

use crate::config::DatabaseSetting;
use crate::links::open;

/// Whose the host is from then on.
#[derive(Clone, Copy)]
pub enum To<'a> {
    /// Kept for the one with this short name, until its front check is there.
    Organization(&'a str),
    /// Whoever comes first, and that can be the one that lost it.
    Anyone,
}

type Named = Mention<OrganizationId>;

/// `from` says that whoever typed this knows from whom they take it, and `to` that they know what comes
/// after. Without both, nothing is done but to say who has it: the app is closed to everyone from the
/// moment its host is gone.
pub async fn free(
    database: &DatabaseSetting,
    typed: &str,
    from: Option<&str>,
    to: Option<To<'_>>,
) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let host = hallkeep_config::values::host_of(typed).ok_or_else(|| {
        format!(
            "{typed:?} is no host. Give it as people open the app, such as wiki.example.com. [value_wrong]"
        )
    })?;
    let store = open(&url).await?;
    let has = store.who_has_host(&host).await.map_err(coded)?;
    let has = has.ok_or_else(|| nobody(&host))?;
    let all = store.organizations().await.map_err(coded)?;
    let holder = all.iter().find(|one| one.id == has.organization);
    let holder = holder.ok_or_else(|| nobody(&host))?;
    let (true, Some(to)) = (from == Some(holder.name.as_str()), to) else {
        return Err(unclear(&host, holder, has));
    };
    let next = match to {
        To::Anyone => None,
        To::Organization(name) => Some(all.iter().find(|one| one.name == name).ok_or_else(|| {
            format!(
                "There is no organization with the short name {name:?} here. Nothing was changed. [organization_not_found]"
            )
        })?),
    };
    if next.is_some_and(|next| next.id == holder.id) {
        return Err(format!(
            "The host {host} is with {} already. Nothing was changed. [organization_unclear]",
            holder.title
        ));
    }
    let until = OffsetDateTime::now_utc() + HOST_KEPT_FOR;
    let keep = next.map(|next| (next.id, until));
    let done = take(&store, &host, holder, has, keep).await?;
    let after = match next {
        Some(next) => format!(
            "It is kept for {}, and nobody else can take it: \"hallkeep front-check add APP --host {host}\", in the organization {}. If they have not done that by {} (UTC), anyone can, and Hallkeep's log says so [kept_host_unused].",
            next.title,
            next.name,
            until.date()
        ),
        None => format!(
            "It is kept for nobody. Until an app has a front check there, anyone can take it, {} too.",
            holder.title
        ),
    };
    Ok(format!("{host} is free. {done}\n\n{after}"))
}

/// Says what was done.
async fn take(
    store: &Store,
    host: &str,
    holder: &Named,
    has: HostHolder,
    keep: Option<(OrganizationId, OffsetDateTime)>,
) -> Result<String, String> {
    let title = &holder.title;
    if has.kept_until.is_some() {
        let was_kept = store.keep_host(host, holder.id, keep).await;
        return was_kept.map_err(coded)?.then(|| {
            format!("It was kept for {title}, whose front check was not there yet, and is not any more.")
        }).ok_or_else(|| nobody(host));
    }
    let by = Acting::operator(holder.id);
    let freed = store.free_host(&by, host, keep).await.map_err(coded)?;
    let freed = freed.ok_or_else(|| nobody(host))?;
    Ok(format!(
        "The app {} of {title} has no front check any more, and the key of its proxy opens nothing. Their audit log says that it was done at the machine, and not for whom.",
        freed.app.name
    ))
}

fn coded(error: hallkeep_store::Error) -> String {
    format!("{error} [{}]", error.code())
}

fn nobody(host: &str) -> String {
    format!(
        "No app has a front check at {host:?}, so nobody keeps it from anyone. Give the host as people open it, such as wiki.example.com, or wiki.example.com:8443 with a port that is not the usual one. [front_check_not_found]"
    )
}

fn unclear(host: &str, holder: &Named, has: HostHolder) -> String {
    let (title, name) = (&holder.title, &holder.name);
    let now = match has.kept_until {
        None => format!(
            "An app of {title} has the host {host}, and nobody can open that app any more once it is freed."
        ),
        Some(until) => format!(
            "No app has the host {host}. It is kept for {title} until {} (UTC).",
            until.date()
        ),
    };
    format!(
        "{now} Say from whom you take it and for whom:\n\n  hallkeep free-host {host} --from {name} --for ORGANIZATION\n      keeps it for that organization until its front check is there, for seven days at most\n  hallkeep free-host {host} --from {name} --for-anyone\n      keeps it for nobody: whoever comes first has it, also {title} again\n\nNothing was changed. [organization_unclear]"
    )
}

//! `hallkeep free-host`: takes the host of an app from the organization that has it. An organization can
//! put a front check at any host, also at one that is another's, and only whoever runs the installation
//! can see who has it and decide between them.

use hallkeep_core::Acting;

use crate::config::DatabaseSetting;
use crate::links::open;

/// `from` says that whoever typed this knows from whom they take it. Without it nothing is done but to
/// say who that is: the app is closed to everyone from the moment its host is gone.
pub async fn free(
    database: &DatabaseSetting,
    host: &str,
    from: Option<&str>,
) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let host = as_kept(host);
    let store = open(&url).await?;
    let coded = |error: hallkeep_store::Error| format!("{error} [{}]", error.code());
    let nobody = || {
        format!(
            "No app has a front check at {host:?}, so nobody keeps it from anyone. Give the host as people open it, such as wiki.example.com, or wiki.example.com:8443 with a port that is not the usual one. [front_check_not_found]"
        )
    };
    let has = store.who_has_host(&host).await.map_err(coded)?;
    let has = has.ok_or_else(nobody)?;
    let all = store.organizations().await.map_err(coded)?;
    let organization = all.into_iter().find(|one| one.id == has);
    let organization = organization.ok_or_else(nobody)?;
    let (title, name) = (&organization.title, &organization.name);
    if from != Some(name.as_str()) {
        return Err(format!(
            "An app of {title} has the host {host}, and nobody can open that app any more once it is freed. If that is right: \"hallkeep free-host {host} --from {name}\". Nothing was changed. [organization_unclear]"
        ));
    }
    let by = Acting::operator(organization.id);
    let freed = store.free_host(&by, &host);
    let freed = freed.await.map_err(coded)?.ok_or_else(nobody)?;
    Ok(format!(
        "{host} is free. The app {} of {title} has no front check any more, and the key of its proxy opens nothing. Their audit log says that it was done at the machine.\n\nThe other organization can take it now: \"hallkeep front-check add APP --host {host}\". Until it does, anyone can, {title} too.",
        freed.app.name
    ))
}

/// The host as front checks have it, from what someone copied out of a browser.
fn as_kept(typed: &str) -> String {
    let typed = typed.trim();
    let host = typed.split_once("://").map_or(typed, |(_, rest)| rest);
    let host = host.split('/').next().unwrap_or_default();
    host.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_found_however_it_is_typed() {
        for typed in [
            "wiki.example.com",
            " Wiki.Example.com ",
            "https://wiki.example.com/",
            "https://wiki.example.com/a/b?c://d",
        ] {
            assert_eq!(as_kept(typed), "wiki.example.com");
        }
        assert_eq!(as_kept("a.example.com:8443"), "a.example.com:8443");
        assert_eq!(as_kept(""), "");
    }
}

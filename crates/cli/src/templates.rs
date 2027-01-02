//! Where in an app the three values stand that Hallkeep gives it, by what `templates/` says of it: for
//! whoever moves in, and for a new secret.

pub use hallkeep_config::templates::{Oidc, Template};
use serde_json::{Value, json};

/// One of the three that an app has of its login server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Its address. Some apps want it in pieces.
    Issuer,
    ClientId,
    Secret,
}

/// Hallkeep's own values, as a template writes them, and what `hallkeep app new-secret` calls them.
const VALUES: &[(&str, &str, Which)] = &[
    ("{issuer}", "Issuer", Which::Issuer),
    ("{discovery_address}", "Discovery address", Which::Issuer),
    (
        "{authorization_address}",
        "Authorization address",
        Which::Issuer,
    ),
    ("{token_address}", "Token address", Which::Issuer),
    ("{userinfo_address}", "Userinfo address", Which::Issuer),
    ("{keys_address}", "Keys address", Which::Issuer),
    ("{sign_out_address}", "Sign-out address", Which::Issuer),
    ("{client_id}", "Client ID", Which::ClientId),
    ("{client_secret}", "Client secret", Which::Secret),
];

/// A setting of the app, as the app calls it, that has one of Hallkeep's values in it.
#[derive(Debug, PartialEq, Eq)]
pub struct Stands<'a> {
    pub setting: &'a str,
    pub which: Which,
    /// What `hallkeep app new-secret` calls the value.
    pub value: &'static str,
    /// The app works without it. Where it is set, it has the old value.
    pub optional: bool,
}

pub fn stands(oidc: &Oidc) -> Vec<Stands<'_>> {
    let values = VALUES.iter().flat_map(|(written, value, which)| {
        let settings = oidc.settings.iter();
        let settings = settings.filter(move |setting| setting.value.contains(written));
        settings.map(move |setting| Stands {
            setting: &setting.field,
            which: *which,
            value,
            optional: setting.optional,
        })
    });
    values.collect()
}

/// Those for one product each. The two general ones say nothing of where something stands.
pub fn all() -> Vec<&'static Template> {
    let all = hallkeep_config::templates::all().iter();
    all.filter(|one| one.is_of_a_product()).collect()
}

/// What to put where in the app, in the shape in which the server says it of one with SAML. The server has
/// nothing to add for one with OpenID Connect, so it is as this command knows it. None when it knows no such
/// template.
pub fn in_the_app(name: &str) -> Option<Value> {
    let template = hallkeep_config::templates::all();
    let template = template.iter().find(|one| one.name == name)?;
    let told = template.told_of_any()?;
    let settings = told.settings.iter().map(|one| {
        json!({
            "field": one.field,
            "value": one.value,
            "secret": one.secret,
            "optional": one.optional,
            "note": one.note,
        })
    });
    let notes = template.notes.iter().map(|one| &one.text);
    Some(json!({
        "template": template.name,
        "title": template.title,
        "first": template.first(),
        "where": { "text": told.place, "address": told.place_address },
        "settings": settings.collect::<Vec<_>>(),
        "once_added": null,
        "notes": notes.collect::<Vec<_>>(),
        "tried": template.is_tried(),
        "version": template.checked.version,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_app_says_where_the_three_stand() {
        let mut without = Vec::new();
        for template in all() {
            let Some(oidc) = template.oidc() else {
                continue;
            };
            assert!(!oidc.place().is_empty());
            let stands = stands(oidc);
            for which in [Which::Issuer, Which::ClientId, Which::Secret] {
                let mut of = stands.iter().filter(|one| one.which == which);
                if !of.any(|one| !one.optional) {
                    without.push((&*template.name, which));
                }
            }
        }
        without.sort_by_key(|one| one.0);
        // These two take none.
        let none = ["1password", "home-assistant"].map(|name| (name, Which::Secret));
        assert_eq!(without, none);
    }
}

//! Where in an app the three values stand that Hallkeep gives it, by what `templates/` says of it: for
//! whoever moves in, and for a new secret.

pub use hallkeep_config::templates::{Oidc, Template};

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

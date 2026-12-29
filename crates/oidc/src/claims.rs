//! What an app is told of a person: by scope, or asked for by name.

use std::collections::BTreeSet;

use hallkeep_core::{ClaimsAsked, Profile, ProofRow, Proven, SignInTells, SignedInBy};
use serde_json::{Map, Value, json};

/// The scopes there are. Any other that an app asks for is passed over.
pub const SCOPES: [&str; 6] = ["openid", "profile", "email", "groups", "roles", OFFLINE];
/// Asks for a refresh token, which an app gets that is set to have one.
pub const OFFLINE: &str = "offline_access";

/// The claims about a person, with the scope that asks for each.
const CLAIMS: [(&str, &str); 8] = [
    ("name", "profile"),
    ("given_name", "profile"),
    ("family_name", "profile"),
    ("preferred_username", "profile"),
    ("email", "email"),
    ("email_verified", "email"),
    ("groups", "groups"),
    ("roles", "roles"),
];

/// The organization that someone came through, which every app is told without asking: an app that is
/// open to several could otherwise show the people of one what is another's. So no scope brings it, and
/// not `groups` either, which an app is not told of another organization's people.
const ORGANIZATION: &str = "organization";

/// Every claim there is, for the discovery document.
pub const ALL: [&str; 20] = [
    "iss",
    "sub",
    "aud",
    "exp",
    "iat",
    "auth_time",
    "nonce",
    "acr",
    "amr",
    "at_hash",
    "sid",
    "name",
    "given_name",
    "family_name",
    "preferred_username",
    "email",
    "email_verified",
    "groups",
    "roles",
    ORGANIZATION,
];

/// What an app asked for in one place of the parameter `claims`.
fn named(claims: &Value, place: &str) -> BTreeSet<&'static str> {
    let asked = claims.get(place).and_then(Value::as_object);
    let is_asked = |name: &str| asked.is_some_and(|asked| asked.contains_key(name));
    let names = CLAIMS.iter().map(|(name, _)| *name);
    names.filter(|name| is_asked(name)).collect()
}

/// The claims for each place, from the scopes and the parameter `claims`. What a scope asks for goes
/// where the standard puts it, to userinfo (OpenID Connect Core, 5.4).
pub fn asked(scopes: &[String], claims: &Value) -> ClaimsAsked {
    let by_scope = CLAIMS
        .iter()
        .filter(|(_, scope)| scopes.iter().any(|asked| asked == scope))
        .map(|(name, _)| *name);
    let mut userinfo = named(claims, "userinfo");
    userinfo.extend(by_scope);
    let owned = |names: BTreeSet<&str>| names.into_iter().map(str::to_owned).collect();
    ClaimsAsked {
        id_token: owned(named(claims, "id_token")),
        userinfo: owned(userinfo),
    }
}

/// What the ID token holds beside what was asked for there by name, for an app that is set to read there
/// what `these` scopes bring: only what comes by one that it was given.
pub fn with_scopes(mut id_token: Vec<String>, given: &[String], these: &[&str]) -> Vec<String> {
    let has = |list: &[String], name: &str| list.iter().any(|one| one == name);
    for (name, scope) in CLAIMS {
        if these.contains(&scope) && has(given, scope) && !has(&id_token, name) {
            id_token.push(name.to_owned());
        }
    }
    id_token
}

/// Those of the names that are left when an app asks for fewer scopes than it was given: without the
/// ones that a scope it leaves out would bring.
pub fn within(names: &[String], given: &[String], asked: &[String]) -> Vec<String> {
    let left_out = |scope: &str| {
        let has = |scopes: &[String]| scopes.iter().any(|one| one == scope);
        has(given) && !has(asked)
    };
    let stays = |name: &&String| {
        let mut of = CLAIMS.iter().filter(|(claim, _)| claim == name);
        of.all(|(_, scope)| !left_out(scope))
    };
    names.iter().filter(stays).cloned().collect()
}

/// The organization, and those of the claims that there is something to say about. Without an address
/// that the person showed to be theirs, there is none, and [`SignInTells::groups`] says when there are no
/// groups.
pub fn tell(names: &[String], tells: &SignInTells, profile: &Profile) -> Map<String, Value> {
    let list = |set: &BTreeSet<String>| Value::from_iter(set.iter().cloned());
    let value = |name: &str| match name {
        "name" => Some(profile.name.clone().into()),
        // Never an empty text: who has none has no such claim.
        "given_name" => profile.given_name.clone().map(Value::from),
        "family_name" => profile.family_name.clone().map(Value::from),
        // Hallkeep has no user names, and one that it made up could be somebody else's in the app. This is the one
        // by which this app was told of them before both came here, and no other app is told it.
        "preferred_username" => profile.name_there.clone().map(Value::from),
        "email" => profile.address.clone().map(Value::from),
        "email_verified" => profile.address.as_ref().map(|_| true.into()),
        "groups" => tells.groups.as_ref().map(list),
        "roles" => Some(list(&tells.roles)),
        _ => None,
    };
    let told = names.iter();
    let mut told: Map<_, _> = told
        .filter_map(|name| Some((name.clone(), value(name)?)))
        .collect();
    let through = &tells.organization;
    let through = json!({"id": through.id, "name": through.name, "title": through.title});
    told.insert(ORGANIZATION.to_owned(), through);
    told
}

/// The addresses among what [`tell`] says for these claims. The id is always told.
pub fn addresses_in(names: &[String], profile: &Profile) -> impl Iterator<Item = String> {
    let is_told = |claim: &str| claim == "sub" || names.iter().any(|name| name == claim);
    let addresses = profile.addresses().filter(move |(claim, _)| is_told(claim));
    addresses.map(|(_, one)| one.to_owned())
}

/// What an access token says of the organization, and the answer about a token: the claim with its id
/// alone, which never changes for a sign-in to an app. An API that checks tokens by itself could otherwise
/// not tell the people of two apart. What the organization is called and the person's roles can change, and
/// userinfo has them.
pub fn through(tells: &SignInTells) -> Value {
    json!({"id": tells.organization.id})
}

/// What an ID token says of someone, without what is of this one token and of the sign-in it came with.
pub fn tell_in_id_token(
    names: &[String],
    tells: &SignInTells,
    profile: &Profile,
) -> Map<String, Value> {
    let mut told = tell(names, tells, profile);
    if let Some(subject) = &profile.subject {
        told.insert("sub".to_owned(), json!(subject));
    }
    let auth_time = tells.auth_time.unix_timestamp();
    told.insert("auth_time".to_owned(), auth_time.into());
    let (amr, acr) = how(&tells.proofs);
    if !amr.is_empty() {
        told.insert("amr".to_owned(), json!(amr));
    }
    if let Some(acr) = acr {
        told.insert("acr".to_owned(), acr.into());
    }
    told
}

/// How the person signed in, in the words of RFC 8176, and what that is worth, which is one of
/// [`ACR_VALUES`]. Of an organization's own login it is not known how it knew them.
pub fn how(proofs: &[ProofRow]) -> (Vec<&'static str>, Option<&'static str>) {
    let mut amr = BTreeSet::new();
    let (mut passkey, mut second_step, mut other) = (false, false, false);
    for proof in proofs {
        match proof.proven {
            // It is a key that the person holds, and it asked for their finger, face or PIN.
            Proven::SignIn(SignedInBy::Passkey) => {
                passkey = true;
                amr.extend(["pop", "mfa"]);
            }
            Proven::SignIn(SignedInBy::Password) => {
                other = true;
                amr.insert("pwd");
            }
            Proven::SignIn(SignedInBy::EmailCode) => {
                other = true;
                amr.insert("otp");
            }
            Proven::SignIn(SignedInBy::OutsideLogin(_)) => {}
            Proven::SecondStep(_) => {
                second_step = true;
                amr.extend(["otp", "mfa"]);
            }
        }
    }
    let acr = match (passkey, other, second_step) {
        (true, _, _) => Some(BY_PASSKEY),
        (false, _, true) => Some("mfa"),
        (false, true, false) => Some("sfa"),
        (false, false, false) => None,
    };
    (amr.into_iter().collect(), acr)
}

/// `phr` resists phishing, and is the name that OpenID gave to it. `mfa` took two steps, and `sfa`
/// one.
pub const ACR_VALUES: [&str; 3] = [BY_PASSKEY, "mfa", "sfa"];
pub const BY_PASSKEY: &str = "phr";

#[cfg(test)]
mod tests {
    use hallkeep_core::{Mention, OrganizationId, OutsideLogin, OutsideLoginId, SecondStep};
    use serde_json::json;
    use time::OffsetDateTime;

    use super::*;

    fn owned(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_scope_asks_for_userinfo_and_a_name_for_its_place() {
        let none = asked(&owned(&["openid"]), &Value::Null);
        assert_eq!(none, ClaimsAsked::default());
        let all = asked(&owned(&SCOPES), &json!({}));
        assert_eq!(all.id_token, owned(&[]));
        assert_eq!(
            all.userinfo,
            owned(&[
                "email",
                "email_verified",
                "family_name",
                "given_name",
                "groups",
                "name",
                "preferred_username",
                "roles"
            ])
        );
        let by_name = json!({
            "userinfo": { "name": { "essential": true }, "email": null, "address": null },
            "id_token": { "groups": null, "auth_time": { "essential": true } },
        });
        let named = asked(&owned(&["openid"]), &by_name);
        assert_eq!(named.userinfo, owned(&["email", "name"]));
        assert_eq!(named.id_token, owned(&["groups"]));
        // What is neither is refused before: see `wanted`.
        let nothing = json!({ "userinfo": null });
        assert_eq!(asked(&[], &nothing), ClaimsAsked::default());
    }

    #[test]
    fn a_scope_that_is_left_out_takes_its_claims_along() {
        let given = owned(&["openid", "email", "groups", "offline_access"]);
        // The name was asked for by itself.
        let names = owned(&["email", "email_verified", "groups", "name"]);
        assert_eq!(within(&names, &given, &given), names);
        let fewer = within(&names, &given, &owned(&["openid", "groups"]));
        assert_eq!(fewer, owned(&["groups", "name"]));
        assert_eq!(within(&names, &given, &[]), owned(&["name"]));
    }

    #[test]
    fn a_scope_counts_for_the_id_token_only_when_the_app_was_given_it() {
        const GROUPS: [&str; 2] = ["groups", "roles"];
        const PROFILE: [&str; 2] = ["profile", "email"];
        for (before, given, these, expected) in [
            (&[][..], &["openid", "email"][..], GROUPS, &[][..]),
            (
                &["groups"],
                &["groups", "roles"],
                GROUPS,
                &["groups", "roles"],
            ),
            (&[], &["openid", "groups"], PROFILE, &[]),
            (
                &[],
                &["openid", "email"],
                PROFILE,
                &["email", "email_verified"],
            ),
            (
                &[],
                &["openid", "profile"],
                PROFILE,
                &["name", "given_name", "family_name", "preferred_username"],
            ),
            (
                &["groups", "email"],
                &["email", "profile", "roles"],
                PROFILE,
                &[
                    "groups",
                    "email",
                    "name",
                    "given_name",
                    "family_name",
                    "preferred_username",
                    "email_verified",
                ],
            ),
        ] {
            let there = with_scopes(owned(before), &owned(given), &these);
            assert_eq!(there, owned(expected), "{given:?}");
        }
    }

    #[test]
    fn a_first_and_a_last_name_are_told_only_when_they_are_there() {
        let tells = SignInTells {
            organization: Mention {
                id: OrganizationId::new(),
                name: "a".to_owned(),
                title: "A".to_owned(),
            },
            groups: None,
            roles: BTreeSet::new(),
            proofs: Vec::new(),
            auth_time: OffsetDateTime::UNIX_EPOCH,
        };
        let names = asked(&owned(&["openid", "profile"]), &Value::Null).userinfo;
        for (given, family) in [
            (None, None),
            (Some("Ana"), None),
            (None, Some("de la Cruz")),
            (Some("Ana"), Some("de la Cruz")),
        ] {
            let profile = Profile {
                subject: None,
                name: "Ana de la Cruz".to_owned(),
                given_name: given.map(str::to_owned),
                family_name: family.map(str::to_owned),
                address: None,
                name_there: None,
            };
            let told = tell(&names, &tells, &profile);
            let claim = |name: &str| told.get(name).and_then(Value::as_str);
            assert_eq!((claim("given_name"), claim("family_name")), (given, family));
            assert_eq!(told.contains_key("given_name"), given.is_some());
            assert_eq!(told.contains_key("family_name"), family.is_some());
            // Without the scope there is neither, whoever has both.
            let without = tell(&owned(&["email"]), &tells, &profile);
            assert!(!without.contains_key("given_name") && !without.contains_key("family_name"));
        }
    }

    /// Refusal: no app is told a user name but the one that it was told before both came here. None is made up.
    #[test]
    fn a_user_name_is_told_only_where_the_app_was_told_it_before() {
        let tells = SignInTells {
            organization: Mention {
                id: OrganizationId::new(),
                name: "a".to_owned(),
                title: "A".to_owned(),
            },
            groups: None,
            roles: BTreeSet::new(),
            proofs: Vec::new(),
            auth_time: OffsetDateTime::UNIX_EPOCH,
        };
        let by_name = json!({ "userinfo": { "preferred_username": null } });
        for (scopes, claims, is_asked) in [
            (&["openid", "profile"][..], &Value::Null, true),
            (&["openid"], &by_name, true),
            (&["openid", "email"], &Value::Null, false),
        ] {
            let names = asked(&owned(scopes), claims).userinfo;
            for name_there in [None, Some("kim")] {
                let profile = Profile {
                    subject: None,
                    name: "Kim Aziz".to_owned(),
                    given_name: None,
                    family_name: None,
                    address: Some("kim.aziz@example.com".to_owned()),
                    name_there: name_there.map(str::to_owned),
                };
                let told = tell(&names, &tells, &profile);
                let told = told.get("preferred_username").and_then(Value::as_str);
                assert_eq!(told, name_there.filter(|_| is_asked), "{scopes:?}");
            }
        }
    }

    #[test]
    fn how_someone_signed_in_is_said_in_the_words_of_the_standard() {
        let passkey = Proven::SignIn(SignedInBy::Passkey);
        let password = Proven::SignIn(SignedInBy::Password);
        let code = Proven::SignIn(SignedInBy::EmailCode);
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(OutsideLogin::of(
            OrganizationId::new(),
            OutsideLoginId::new(),
            uuid::Uuid::nil(),
        )));
        let step = Proven::SecondStep(SecondStep::Totp);
        for (proven, amr, acr) in [
            (vec![passkey], vec!["mfa", "pop"], Some("phr")),
            (
                vec![passkey, password],
                vec!["mfa", "pop", "pwd"],
                Some("phr"),
            ),
            (vec![password], vec!["pwd"], Some("sfa")),
            (vec![code], vec!["otp"], Some("sfa")),
            (vec![password, step], vec!["mfa", "otp", "pwd"], Some("mfa")),
            (vec![outside], vec![], None),
            (vec![outside, step], vec!["mfa", "otp"], Some("mfa")),
        ] {
            let proof = |proven| ProofRow::new(proven, OffsetDateTime::UNIX_EPOCH);
            let proofs: Vec<_> = proven.into_iter().map(proof).collect();
            assert_eq!(how(&proofs), (amr, acr));
            assert!(acr.is_none_or(|acr| ACR_VALUES.contains(&acr)));
        }
    }
}

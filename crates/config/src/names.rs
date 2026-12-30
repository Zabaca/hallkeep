//! What a name that nothing has was probably meant to be.

/// What others call our fields. These are the names an agent has learned elsewhere.
const ELSEWHERE: &[(&str, &str)] = &[
    ("acs_url", "addresses"),
    ("app_url", "launch_address"),
    ("callback_url", "redirect_addresses"),
    ("callback_urls", "redirect_addresses"),
    ("callbacks", "redirect_addresses"),
    ("client_secret", "secret"),
    ("client_name", "title"),
    ("description", "title"),
    ("display_name", "title"),
    ("email", "address"),
    ("encryption", "security"),
    ("entity_id", "id"),
    ("env", "variable"),
    ("expires_in", "expires_in_days"),
    ("from", "sender"),
    ("from_address", "sender"),
    ("from_name", "sender_name"),
    ("group_id", "group"),
    ("group_ids", "groups"),
    ("group_name", "group"),
    ("label", "title"),
    ("grants", "access"),
    ("homepage", "launch_address"),
    ("hosted_domain", "only_domain"),
    ("hostname", "host"),
    ("mfa", "second_step"),
    ("name_id_format", "format"),
    ("member", "person"),
    ("member_id", "person"),
    ("membership", "person"),
    ("pkce", "pkce_required"),
    ("people", "members"),
    ("post_logout_redirect_uris", "logout_addresses"),
    ("redirect_uri", "redirect_addresses"),
    ("redirect_uris", "redirect_addresses"),
    ("redirect_urls", "redirect_addresses"),
    ("server", "host"),
    ("sign_in_rules", "rules"),
    ("slug", "name"),
    ("smtp_host", "host"),
    ("smtp_port", "port"),
    ("sso_url", "sign_in_address"),
    ("retention_days", "audit_kept_days"),
    ("session_idle_minutes", "idle_minutes"),
    ("tls", "security"),
    ("url", "launch_address"),
    ("user", "person"),
    ("user_id", "person"),
    ("users", "members"),
    ("username", "person"),
    ("username", "login"),
    ("user", "login"),
];

fn last(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The known name that this one was probably meant to be. A name can have the place it is in before it,
/// with a dot between.
pub fn nearest<'a>(name: &str, known: &[&'a str]) -> Option<&'a str> {
    let sent = last(name).to_lowercase().replace('-', "_");
    // Comparing takes the product of the lengths, and no field's name is this long.
    if sent.len() > 64 {
        return None;
    }
    let named = |other: &str| known.iter().copied().find(|known| last(known) == other);
    let elsewhere = ELSEWHERE.iter().filter(|(theirs, _)| *theirs == sent);
    let meant = elsewhere.filter_map(|(_, ours)| named(ours)).next();
    let near = || {
        let scored = known.iter().map(|known| {
            (
                strsim::normalized_damerau_levenshtein(&sent, last(known)),
                *known,
            )
        });
        let best = scored.max_by(|one, other| one.0.total_cmp(&other.0));
        best.filter(|(score, _)| *score >= 0.6)
            .map(|(_, known)| known)
    };
    named(&sent).or(meant).or_else(near)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_name_is_found_by_its_letters_or_by_what_others_call_it() {
        let known = ["title", "redirect_addresses", "launch_address"];
        for (sent, meant) in [
            ("titel", Some("title")),
            ("Launch-Address", Some("launch_address")),
            ("callback_url", Some("redirect_addresses")),
            ("url", Some("launch_address")),
            ("colour", None),
        ] {
            assert_eq!(nearest(sent, &known), meant, "{sent}");
        }
        assert_eq!(nearest("title", &[]), None);
        assert_eq!(nearest(&"title".repeat(20), &known), None);
    }
}

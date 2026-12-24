//! Where an app finds the parts of OpenID Connect. The crate `oidc` answers there, and the API tells
//! whoever adds an app, whose settings page often asks for each of them.

/// The addresses under an issuer. Only the first is the standard's. The others are in what it answers,
/// and never change, since apps keep them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OidcAddresses {
    pub discovery: String,
    pub authorization: String,
    pub token: String,
    pub userinfo: String,
    pub keys: String,
    pub sign_out: String,
}

impl OidcAddresses {
    pub const DISCOVERY: &str = "/.well-known/openid-configuration";
    pub const AUTHORIZATION: &str = "/oauth/authorize";
    pub const TOKEN: &str = "/oauth/token";
    pub const USERINFO: &str = "/oauth/userinfo";
    pub const KEYS: &str = "/oauth/keys";
    pub const SIGN_OUT: &str = "/oauth/sign-out";

    /// `issuer` is the stored one, which has no slash at the end.
    pub fn of(issuer: &str) -> Self {
        let at = |path| format!("{issuer}{path}");
        Self {
            discovery: at(Self::DISCOVERY),
            authorization: at(Self::AUTHORIZATION),
            token: at(Self::TOKEN),
            userinfo: at(Self::USERINFO),
            keys: at(Self::KEYS),
            sign_out: at(Self::SIGN_OUT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apps keep these addresses, so a change here breaks them.
    #[test]
    fn the_addresses_are_these() {
        let made = OidcAddresses::of("https://login.example.com");
        let expected = OidcAddresses {
            discovery: "https://login.example.com/.well-known/openid-configuration".to_owned(),
            authorization: "https://login.example.com/oauth/authorize".to_owned(),
            token: "https://login.example.com/oauth/token".to_owned(),
            userinfo: "https://login.example.com/oauth/userinfo".to_owned(),
            keys: "https://login.example.com/oauth/keys".to_owned(),
            sign_out: "https://login.example.com/oauth/sign-out".to_owned(),
        };
        assert_eq!(made, expected);
    }
}

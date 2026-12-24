//! The address people reach an installation at, as whoever starts it gives it.

use std::fmt;
use std::str::FromStr;

use url::{Host, Url};

/// Scheme, host and port, and nothing after them. Setup stores it as the issuer, for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicAddress {
    origin: String,
    domain: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BadAddress {
    #[error("It is not a web address. Give the whole of it, such as https://login.example.com")]
    NotAnAddress,
    #[error(
        "It has to begin with https://, because browsers allow passkeys nowhere else. To try Hallkeep out on this machine, http://localhost:8080 works."
    )]
    NotSecure,
    #[error(
        "It is a number, and passkeys need a name. Give one, such as https://login.example.com"
    )]
    NoName,
    #[error(
        "It has something after the host. Give only the start, such as https://login.example.com"
    )]
    TooLong,
}

impl PublicAddress {
    /// Without a slash at the end.
    pub fn as_str(&self) -> &str {
        &self.origin
    }

    /// The host, which passkeys are tied to.
    pub fn domain(&self) -> &str {
        &self.domain
    }
}

impl fmt::Display for PublicAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.origin)
    }
}

impl FromStr for PublicAddress {
    type Err = BadAddress;

    fn from_str(given: &str) -> Result<Self, BadAddress> {
        let url = Url::parse(given.trim()).map_err(|_| BadAddress::NotAnAddress)?;
        let domain = match url.host() {
            Some(Host::Domain(domain)) if !domain.ends_with('.') => domain.to_owned(),
            Some(Host::Domain(_)) | None => return Err(BadAddress::NotAnAddress),
            Some(Host::Ipv4(_) | Host::Ipv6(_)) => return Err(BadAddress::NoName),
        };
        let here = domain == "localhost" || domain.ends_with(".localhost");
        match url.scheme() {
            "https" => {}
            "http" if here => {}
            _ => return Err(BadAddress::NotSecure),
        }
        let origin = url.origin().ascii_serialization();
        // A name before the host, a path, a question or a part of a page would all be left out.
        if url.as_str() != format!("{origin}/") {
            return Err(BadAddress::TooLong);
        }
        Ok(Self { origin, domain })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_kept_as_apps_will_see_it() {
        for (given, origin, domain) in [
            (
                "https://login.example.com",
                "https://login.example.com",
                "login.example.com",
            ),
            (
                " https://Login.Example.com:443/ ",
                "https://login.example.com",
                "login.example.com",
            ),
            (
                "https://login.example.com:8443",
                "https://login.example.com:8443",
                "login.example.com",
            ),
            (
                "http://localhost:8080",
                "http://localhost:8080",
                "localhost",
            ),
            (
                "http://app.localhost/",
                "http://app.localhost",
                "app.localhost",
            ),
            (
                "https://bücher.example",
                "https://xn--bcher-kva.example",
                "xn--bcher-kva.example",
            ),
        ] {
            let address: PublicAddress = given.parse().unwrap();
            assert_eq!((address.as_str(), address.domain()), (origin, domain));
            assert_eq!(address.to_string(), origin);
        }
    }

    #[test]
    fn an_address_that_passkeys_or_apps_could_not_use_is_refused() {
        use BadAddress::*;
        for (given, why) in [
            ("", NotAnAddress),
            ("login.example.com", NotAnAddress),
            ("https://", NotAnAddress),
            ("mailto:robin@example.com", NotAnAddress),
            ("https://login.example.com.", NotAnAddress),
            ("http://login.example.com", NotSecure),
            ("http://localhost.example.com", NotSecure),
            ("http://notlocalhost", NotSecure),
            ("ftp://login.example.com", NotSecure),
            ("https://192.0.2.1", NoName),
            ("http://127.0.0.1:8080", NoName),
            ("https://[2001:db8::1]", NoName),
            ("https://login.example.com/path", TooLong),
            ("https://login.example.com?a=b", TooLong),
            ("https://login.example.com#a", TooLong),
            ("https://robin@login.example.com", TooLong),
            ("https://robin:secret@login.example.com", TooLong),
        ] {
            assert_eq!(given.parse::<PublicAddress>(), Err(why), "{given}");
        }
    }
}

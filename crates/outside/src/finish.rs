//! The last step: the code is exchanged, and what comes is judged. The tokens live here and nowhere else.

use serde_json::Value;
use time::OffsetDateTime;
use url::{Url, form_urlencoded};
use zeroize::Zeroizing;

use crate::json::{self, Object};
use crate::login::SecretIn;
use crate::said::{Claimed, Claims, How, MOST_ADDRESSES, Outsider, Said, TheirAddress, claimed};
use crate::sending::{Answer, ShownBy, ask};
use crate::{Back, Fault, Kind, Login, Method, Request, Secret, Sends, Server, token};

/// Where GitHub's API tells who a token is of.
const GITHUB_PERSON: &str = "https://api.github.com/user";
/// Their addresses, as many as one page has.
const GITHUB_ADDRESSES: &str = "https://api.github.com/user/emails?per_page=100";
const GITHUB_ACCEPTS: &str = "application/vnd.github+json";

impl Back<'_> {
    /// Exchanges the code, judges what comes, and says who it is. `server` gets newer keys when it needs
    /// them, and can be kept as it is afterwards.
    pub async fn finish(
        self,
        sends: &impl Sends,
        server: &mut Server,
        now: OffsetDateTime,
    ) -> Result<Said, Fault> {
        server.is_of(self.login)?;
        // Asking the other server took a while, perhaps.
        if self.begun.is_over(now) {
            return Err(Fault::Over);
        }
        let answer = Object::read(&ask(sends, self.exchange(server)).await?.exchanged()?.body)
            .ok_or(Fault::Unreadable)?;
        let is_bearer = |kind: &str| kind.eq_ignore_ascii_case("bearer");
        let access_token = answer.text("access_token").map(Secret::new);
        let access_token = access_token
            .filter(|token| token.fits() && answer.text("token_type").is_some_and(is_bearer))
            .ok_or(Fault::Unreadable)?;
        if self.login.kind == Kind::GitHub {
            return github(self.login, sends, access_token).await;
        }

        let id_token = answer.text("id_token").ok_or(Fault::Nobody)?;
        let id_token = Zeroizing::new(id_token.to_owned());
        // What they sent is let go before anything more is asked, here and below.
        drop(answer);
        let signed = server.signed(&id_token, sends, now).await?;
        let judged = token::judge(&signed, self.login, &self.begun, access_token.shown(), now)?;
        let (who, how, signed_in_at) = judged;
        let mut claims = Claims::of(&signed);
        drop(signed);
        // A strict server says no more in the token than who it is (OpenID Connect Core, 5.4).
        let claims = match &server.userinfo {
            Some(at) if claims.name.is_none() || claims.addresses.is_empty() => {
                match more(sends, at, access_token, &who).await {
                    Ok(more) => {
                        claims.or(more);
                        Ok(claims)
                    }
                    Err(Fault::TwoPeople) => return Err(Fault::TwoPeople),
                    // Who it is stands already.
                    Err(fault) => Err(fault),
                }
            }
            _ => Ok(claims),
        };
        Ok(Said {
            came_back_to: self.login.returns_to.clone(),
            who,
            claims,
            how,
            signed_in_at,
        })
    }

    fn exchange(&self, server: &Server) -> Request {
        let mut form = form_urlencoded::Serializer::new(String::new());
        form.append_pair("grant_type", "authorization_code")
            .append_pair("code", &self.code)
            .append_pair("redirect_uri", self.login.returns_to.as_str())
            .append_pair("code_verifier", &self.begun.verifier);
        let shown_by = match server.secret_in {
            SecretIn::Header => ShownBy::Us {
                client_id: self.login.client_id.clone(),
                secret: self.login.secret.clone(),
            },
            SecretIn::Form => {
                form.append_pair("client_id", &self.login.client_id)
                    .append_pair("client_secret", self.login.secret.shown());
                ShownBy::Nothing
            }
        };
        Request {
            method: Method::Post,
            address: server.token.clone(),
            shown_by,
            accept: "application/json",
            form: Some(Zeroizing::new(form.finish())),
        }
    }
}

impl Answer {
    /// The answer to a code, unless it is a no. GitHub says no with the number 200.
    fn exchanged(self) -> Result<Self, Fault> {
        if self.is_their_fault() {
            return Err(Fault::NoAnswer);
        }
        let read = Object::read(&self.body);
        match read.as_ref().and_then(|read| read.text("error")) {
            Some("invalid_client" | "unauthorized_client" | "incorrect_client_credentials") => {
                Err(Fault::ClientRefused)
            }
            Some("redirect_uri_mismatch") => Err(Fault::ReturnAddressRefused),
            Some("invalid_grant" | "bad_verification_code") => Err(Fault::Over),
            Some(_) => Err(Fault::TheyRefused),
            None if self.status == 200 => Ok(self),
            None if self.status == 401 => Err(Fault::ClientRefused),
            None => Err(Fault::Unreadable),
        }
    }

    /// The answer to a question that only the person's token opens.
    fn told(self) -> Result<Self, Fault> {
        match self.status {
            200 => Ok(self),
            _ if self.is_their_fault() => Err(Fault::NoAnswer),
            _ => Err(Fault::Unreadable),
        }
    }
}

fn of_the_person(address: Url, token: Secret, accept: &'static str) -> Request {
    Request {
        method: Method::Get,
        address,
        shown_by: ShownBy::Person(token),
        accept,
        form: None,
    }
}

/// What the server tells of the person beside its ID token. It has to be about the same one.
async fn more(
    sends: &impl Sends,
    at: &Url,
    token: Secret,
    who: &Outsider,
) -> Result<Claims, Fault> {
    let request = of_the_person(at.clone(), token, "application/json");
    let answer = ask(sends, request).await?.told()?;
    let told = Object::read(&answer.body).ok_or(Fault::Unreadable)?;
    if token::subject(&told)? != who.subject {
        return Err(Fault::TwoPeople);
    }
    Ok(Claims::of(&told))
}

/// GitHub's own way: the token is asked whose it is. That answer is the sign-in, so without it there is none.
async fn github(login: &Login, sends: &impl Sends, token: Secret) -> Result<Said, Fault> {
    let at = |address: &str| Url::parse(address).map_err(|_| Fault::UnfitAddress);
    let request = of_the_person(at(GITHUB_PERSON)?, token.clone(), GITHUB_ACCEPTS);
    let answer = ask(sends, request).await?.told()?;
    let person = Object::read(&answer.body).ok_or(Fault::Unreadable)?;
    let number = person.get("id").and_then(Value::as_u64);
    let number = number.filter(|number| *number > 0).ok_or(Fault::Nobody)?;
    let name = person.text("name").and_then(claimed);
    drop(person);
    drop(answer);
    let addresses = async {
        let request = of_the_person(at(GITHUB_ADDRESSES)?, token, GITHUB_ACCEPTS);
        let answer = ask(sends, request).await?;
        // So it answers an app that has not the permission.
        if matches!(answer.status, 403 | 404) {
            return Err(Fault::AddressesRefused);
        }
        let answer = answer.told()?;
        let all = json::list(&answer.body).ok_or(Fault::Unreadable)?;
        Ok::<_, Fault>(
            all.into_iter()
                .filter_map(Object::of)
                .filter_map(|one| {
                    Some(Claimed(TheirAddress {
                        address: claimed(one.text("email")?)?.0,
                        they_call_it_verified: one.is_true("verified"),
                        is_main: one.is_true("primary"),
                    }))
                })
                .take(MOST_ADDRESSES)
                .collect(),
        )
    };
    let claims = addresses.await.map(|addresses| Claims { name, addresses });
    Ok(Said {
        came_back_to: login.returns_to().clone(),
        who: Outsider {
            issuer: login.issuer().to_owned(),
            subject: number.to_string(),
        },
        claims,
        how: How::default(),
        signed_in_at: None,
    })
}

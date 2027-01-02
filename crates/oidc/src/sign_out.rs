//! Signing out that begins at an app (OpenID Connect RP-Initiated Logout).
//!
//! An app that shows an ID token of ours says with it which sign-in is to end. That sign-in to the app
//! ends at once. The person is signed out of Hallkeep without being asked when it was begun with the
//! session of this browser. Everyone else is asked on a page of the sign-in pages, because any site can
//! send a browser here: also when it is the same person, whose token of another day or another browser
//! somebody else may hold.
//!
//! A session that is over by its time is signed out of as well, for as long as a sign-in to an app that
//! was begun with it goes on.
//!
//! They go back to the app only by an address that it registered, and by themselves only when an app
//! showed whose it is. After the page that asks, the way back is a link: a page of ours may not send
//! a form that ends at an app.
//!
//! When something is wrong with the request, nothing is ended and nobody is sent anywhere.

use axum::Extension;
use axum::extract::rejection::{QueryRejection, RawFormRejection};
use axum::extract::{Query, RawForm, RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Response;
use hallkeep_core::{
    AskedAt, CameFrom, ConnectedApp, Look, OidcAddresses, PendingRequest, PersonId, RequestFault,
    SessionId, ToSignOut,
};
use hallkeep_keys::{Cookies, TokenKind};
use hallkeep_visits::{By, Failed, GoOn, Stop, cookies, redirect, set_cookie};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use url::form_urlencoded;
use uuid::Uuid;

use crate::parameters::Parameters;
use crate::problem::{PageProblem, Wrong};
use crate::redirect::after_sign_out;
use crate::{App, Pages, SIGNED_OUT, Storage};

/// The parameters that mean something here. `logout_hint` and `ui_locales` are passed over.
pub const PARAMETERS: &[&str] = &[
    "id_token_hint",
    "client_id",
    "post_logout_redirect_uri",
    "state",
];

/// What the last page says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedOut {
    /// This server's address.
    pub issuer: String,
    /// The title of the app they came from, and the address there that they can go back to.
    pub back: Option<(String, String)>,
    /// That app's look.
    pub look: Look,
}

/// What is kept while the person is asked. It is held against the app again when they have answered.
#[derive(Serialize, Deserialize)]
struct Kept {
    client_id: String,
    address: String,
    state: Option<String>,
}

/// What an ID token says of the sign-in that it came with.
#[derive(Deserialize)]
struct Hint {
    sub: String,
    sid: Uuid,
}

/// A request with nothing wrong with it.
struct Asked {
    /// None when the app did not say which it is. Then there is no way back to it either.
    app: Option<ConnectedApp>,
    hint: Option<Hint>,
    /// What was sent, which is registered, and what goes with it.
    address: Option<(String, Option<String>)>,
}

impl Asked {
    /// Where the person can go back to.
    fn back(&self) -> Option<String> {
        let (address, state) = self.address.as_ref()?;
        after_sign_out(self.app.as_ref()?, address, state.as_deref())
    }
}

pub async fn by_get<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    RawQuery(sent): RawQuery,
    headers: HeaderMap,
) -> Response {
    let app = app.at(AskedAt::SignOut).from(from);
    let sent = Parameters::read(sent.unwrap_or_default().as_bytes(), PARAMETERS);
    app.show(app.sign_out(&headers, &sent).await, &headers)
}

/// A browser does not send our cookies with a form of another site, so it is sent here once more
/// without the form.
pub async fn by_post<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    headers: HeaderMap,
    sent: Result<RawForm, RawFormRejection>,
) -> Response {
    let app = app.at(AskedAt::SignOut).from(from);
    let answer = async {
        let Ok(RawForm(sent)) = sent else {
            let wrong = Wrong::unreadable("The request is no form, or a longer one than is read.");
            return Err(app.wrong_sign_out(None, &wrong).await?);
        };
        let issuer = app.issuer().await?.ok_or(PageProblem::NotSetUp)?;
        let sent = Parameters::read(&sent, PARAMETERS);
        if let Err(wrong) = sent.whole() {
            return Err(app.wrong_sign_out(None, &wrong).await?);
        }
        let mut query = form_urlencoded::Serializer::new(String::new());
        for name in PARAMETERS {
            if let Some(value) = sent.get(name) {
                query.append_pair(name, value);
            }
        }
        let to = OidcAddresses::of(&issuer).sign_out;
        Ok(redirect(&format!("{to}?{}", query.finish()))?)
    };
    app.show(answer.await, &headers)
}

/// Where someone comes back to who was asked and signed out.
pub async fn done<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    asked: Result<Query<GoOn>, QueryRejection>,
    headers: HeaderMap,
) -> Response {
    app.show(app.signed_out(&headers, asked.ok()).await, &headers)
}

impl<S: Storage, P: Pages> App<S, P> {
    /// Writes down what is wrong, for the page that says so.
    async fn wrong_sign_out(
        &self,
        app: Option<&ConnectedApp>,
        wrong: &Wrong,
    ) -> Result<PageProblem, Failed> {
        let reference = self.note(app, wrong).await?;
        Ok(PageProblem::SignOut { reference })
    }

    async fn read_sign_out(
        &self,
        issuer: &str,
        sent: &Parameters,
    ) -> Result<Result<Asked, (Option<ConnectedApp>, Wrong)>, Failed> {
        if let Err(wrong) = sent.whole() {
            return Ok(Err((None, wrong)));
        }
        let client_id = sent.get("client_id");
        let hint = match sent.get("id_token_hint") {
            None => None,
            Some(token) => {
                let now = OffsetDateTime::now_utc();
                let known = &self.keys(now)?.known;
                match known.check_hint::<Hint>(token, issuer, now) {
                    Ok(read) => Some(read),
                    Err(error) => {
                        let detail = "The id_token_hint is no ID token of Hallkeep. Send the last one that the app got, as it came.";
                        let why = RequestFault::SignOutHint;
                        let wrong = Wrong::new(why, "invalid_request", detail).sent(error.code());
                        // Said by the app alone, and good enough for whose log it is in.
                        return Ok(Err((self.app(client_id).await?, wrong)));
                    }
                }
            }
        };
        let audience = hint.as_ref().map(|(audience, _)| audience.as_str());
        let app = match audience.or(client_id) {
            None => None,
            Some(id) => {
                let app = self.app(Some(id)).await?;
                if app.is_none() {
                    let detail = "No app has this client_id.";
                    let wrong = Wrong::new(RequestFault::AppUnknown, "invalid_client", detail);
                    return Ok(Err((None, wrong.sent_client_id(id))));
                }
                app
            }
        };
        if let (Some(audience), Some(client_id)) = (audience, client_id)
            && audience != client_id
        {
            let detail = "The id_token_hint was made for another app than the one in client_id.";
            let wrong = Wrong::new(RequestFault::SignOutHint, "invalid_request", detail);
            return Ok(Err((app, wrong.sent_client_id(client_id))));
        }
        let hint = hint.map(|(_, hint)| hint);
        let address = sent.get("post_logout_redirect_uri");
        let state = sent.get("state");
        // Whose address it is cannot be said without the app, and so it is no way back.
        let (Some(of), Some(address)) = (&app, address) else {
            return Ok(Ok(Asked {
                app,
                hint,
                address: None,
            }));
        };
        if after_sign_out(of, address, state).is_none() {
            let detail = "This post_logout_redirect_uri is not one of the app's.";
            let wrong = Wrong::new(RequestFault::SignOutAddress, "invalid_request", detail)
                .instead_of(address, &of.logout_addresses);
            return Ok(Err((app, wrong)));
        }
        let address = Some((address.to_owned(), state.map(str::to_owned)));
        Ok(Ok(Asked { app, hint, address }))
    }

    /// What there is at this browser to sign out of.
    async fn to_sign_out(
        &self,
        headers: &HeaderMap,
        issuer: &str,
    ) -> Result<Option<ToSignOut>, Failed> {
        let cookie = Cookies::of(issuer).read(cookies(headers), TokenKind::Session);
        let Some(cookie) = cookie else {
            return Ok(None);
        };
        let (cookie, now) = (*cookie.hash().as_bytes(), OffsetDateTime::now_utc());
        let found = self.storage.to_sign_out(cookie, now).await;
        found.map_err(Failed::stored::<S>)
    }

    /// Ends the sign-in that an ID token came with, and says with which session it was begun.
    async fn end_hinted(
        &self,
        app: &ConnectedApp,
        hint: &Hint,
    ) -> Result<Option<SessionId>, Failed> {
        let found = self.storage.app_session(hint.sid, app.owner).await;
        let found = found.map_err(Failed::stored::<S>)?;
        let Some(known) = found.filter(|known| known.profile.subject.as_ref() == Some(&hint.sub))
        else {
            return Ok(None);
        };
        let now = OffsetDateTime::now_utc();
        let ended = self
            .storage
            .sign_out_of_app(known.person, known.app_session, now);
        ended.await.map_err(Failed::stored::<S>)?;
        Ok(known.session)
    }

    async fn sign_out(
        &self,
        headers: &HeaderMap,
        sent: &Parameters,
    ) -> Result<Response, PageProblem> {
        let issuer = self.issuer().await?.ok_or(PageProblem::NotSetUp)?;
        let asked = match self.read_sign_out(&issuer, sent).await? {
            Ok(asked) => asked,
            Err((app, wrong)) => {
                return Err(self.wrong_sign_out(app.as_ref(), &wrong).await?);
            }
        };
        // First, because a session that is over may have nothing left but the sign-in that this ends.
        let here = self.to_sign_out(headers, &issuer).await?;
        let begun_with = match (&asked.app, &asked.hint) {
            (Some(app), Some(hint)) => self.end_hinted(app, hint).await?,
            _ => None,
        };
        match here {
            Some(here) if begun_with != Some(here.session) => {
                self.ask_first(headers, &issuer, here.person, &asked).await
            }
            Some(here) => {
                let now = OffsetDateTime::now_utc();
                let ended = self.storage.end_session(here.person, here.session, now);
                ended.await.map_err(Failed::stored::<S>)?;
                let mut response = self.go_back(&issuer, &asked).await?;
                let all = Cookies::of(&issuer);
                set_cookie(&mut response, &all.clear(TokenKind::Session))?;
                // Whoever comes next at this browser would read whose address was typed there.
                set_cookie(&mut response, &all.forget_typed())?;
                Ok(response)
            }
            // Their session was over before, and what they typed can still be there.
            None => {
                let mut response = self.go_back(&issuer, &asked).await?;
                set_cookie(&mut response, &Cookies::of(&issuer).forget_typed())?;
                Ok(response)
            }
        }
    }

    /// By itself only when an app showed whose it is. Otherwise any site could send people on from our
    /// address.
    async fn go_back(&self, issuer: &str, asked: &Asked) -> Result<Response, PageProblem> {
        match (asked.back(), &asked.hint) {
            (Some(back), Some(_)) => Ok(redirect(&back)?),
            (back, _) => Ok(self.last_page(issuer, asked.app.as_ref(), back).await),
        }
    }

    async fn last_page(
        &self,
        issuer: &str,
        app: Option<&ConnectedApp>,
        back: Option<String>,
    ) -> Response {
        // They are signed out, and are told so also where the look cannot be read.
        let of = match app {
            Some(app) => self.storage.of_app(app.app.id).await.ok().flatten(),
            None => None,
        };
        let title = app.map(|app| app.app.title.clone());
        self.pages.signed_out(SignedOut {
            issuer: issuer.to_owned(),
            back: title.zip(back),
            look: of.map(|of| of.look).unwrap_or_default(),
        })
    }

    async fn ask_first(
        &self,
        headers: &HeaderMap,
        issuer: &str,
        person: PersonId,
        asked: &Asked,
    ) -> Result<Response, PageProblem> {
        let (Some(app), Some((address, state))) = (&asked.app, &asked.address) else {
            return Ok(redirect(&format!("{issuer}/sign-out"))?);
        };
        let kept = Kept {
            client_id: app.client_id.clone(),
            address: address.clone(),
            state: state.clone(),
        };
        let request = PendingRequest {
            app: Some(app.app.clone()),
            continue_at: SIGNED_OUT.to_owned(),
            data: serde_json::to_string(&kept).map_err(Failed::new)?,
        };
        let by = By {
            headers,
            issuer,
            from: self.from,
            person: Some(person),
            at: Some((app.owner, app.app.id)),
        };
        let to = |request| format!("{issuer}/sign-out?request={request}");
        Ok(self.visits().keep_and_send(&by, &request, to).await?)
    }

    async fn signed_out(
        &self,
        headers: &HeaderMap,
        asked: Option<Query<GoOn>>,
    ) -> Result<Response, PageProblem> {
        let issuer = self.issuer().await?.ok_or(PageProblem::NotSetUp)?;
        // The page says that they are signed out, so it has to be so.
        if self.to_sign_out(headers, &issuer).await?.is_some() {
            return Ok(redirect(&format!("{issuer}/sign-out"))?);
        }
        let Some(Query(asked)) = asked else {
            return Ok(self.last_page(&issuer, None, None).await);
        };
        let kept: Kept = match self.visits().kept(headers, &asked, SIGNED_OUT).await {
            Ok((kept, _)) => kept,
            // They are signed out all the same.
            Err(Stop::RequestOver) => return Ok(self.last_page(&issuer, None, None).await),
            Err(stop) => return Err(stop.into()),
        };
        let app = self.app(Some(&kept.client_id)).await?;
        let back = app
            .as_ref()
            .and_then(|app| after_sign_out(app, &kept.address, kept.state.as_deref()));
        Ok(self.last_page(&issuer, app.as_ref(), back).await)
    }
}

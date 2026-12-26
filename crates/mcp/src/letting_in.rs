//! From a program that sends somebody here to the code that it gets back: the authorization endpoint of
//! the authorization specification of MCP, but for its page, which is among those of `signin`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hallkeep_core::{
    Acting, AgentId, AgentMay, AgentSignIns, Failure, LetIn, LetsAgentsIn, NewAgentSignIn,
    NotLetIn, Program, REQUEST_LASTS, Role, most_for_agent,
};
use hallkeep_keys::{RandomToken, TokenKind, text_hash};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::OnceCell;
use url::form_urlencoded;

use crate::program::{
    ReadsAddresses, address_of, agent_name, may_answer_at, name_in, without_port,
};
use crate::{authorizes_as, resource};

/// The longest `state` that is given back.
const LONGEST_STATE: usize = 1000;

/// So many programs are remembered at once, and each for as long as the request is kept that names it.
const MOST_KNOWN: usize = 1000;
/// Why a program could not be read is told again for so long, and then it is asked anew.
const TOLD_AGAIN: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct LettingIn<S, R> {
    pub(crate) storage: S,
    pub(crate) reads: R,
    pub(crate) asked: Asked,
}

type Found = Arc<OnceCell<Result<Program, NotLetIn>>>;

/// What the programs said that sent somebody here. Each is asked once, however often its page is loaded:
/// otherwise whoever loads it has Hallkeep send as much as they like to an address of their choice.
#[derive(Clone, Default)]
pub struct Asked(Arc<Mutex<HashMap<String, (Instant, Found)>>>);

impl Asked {
    fn about(&self, wants: &str) -> Found {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        all.retain(|_, (until, _)| now < *until);
        if all.len() >= MOST_KNOWN {
            let oldest = all.iter().min_by_key(|(_, (until, _))| *until);
            if let Some(oldest) = oldest.map(|(wants, _)| wants.clone()) {
                all.remove(&oldest);
            }
        }
        let lasts = REQUEST_LASTS.try_into().unwrap_or(TOLD_AGAIN);
        let new = || (now + lasts, Found::default());
        all.entry(text_hash(wants)).or_insert_with(new).1.clone()
    }

    fn not_for_long(&self, wants: &str) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((until, _)) = all.get_mut(&text_hash(wants)) {
            *until = (*until).min(Instant::now() + TOLD_AGAIN);
        }
    }
}

/// What a program wants, which the page keeps meanwhile.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Wants {
    client_id: String,
    redirect_address: String,
    state: Option<String>,
    code_challenge: String,
}

fn wrong(detail: &str) -> NotLetIn {
    NotLetIn {
        detail: detail.to_owned(),
        fix: "Nobody was let in. Begin again in the program. If it says the same again, whoever makes the program has to mend it.".to_owned(),
    }
}

/// A parameter that was sent once, in letters that can be seen.
fn one(query: &str, name: &str) -> Result<Option<String>, NotLetIn> {
    let mut all = form_urlencoded::parse(query.as_bytes()).filter(|(sent, _)| sent == name);
    let found = all.next().map(|(_, value)| value.into_owned());
    let found = found.filter(|value| !value.is_empty());
    let is_plain = found
        .as_ref()
        .is_none_or(|value| !value.contains(|letter: char| letter.is_control()));
    if all.next().is_some() || !is_plain {
        return Err(wrong(&format!(
            "The program sent \"{name}\" twice, or in a way that cannot be read."
        )));
    }
    Ok(found)
}

fn read(issuer: &str, query: &str) -> Result<Wants, NotLetIn> {
    let needed = |name: &str| {
        let found = one(query, name)?;
        found.ok_or_else(|| wrong(&format!("The program did not send \"{name}\".")))
    };
    let client_id = needed("client_id")?;
    address_of(&client_id)?;
    let redirect_address = needed("redirect_uri")?;
    if !may_answer_at(&redirect_address) {
        return Err(wrong(
            "The program asked to be answered at an address that is neither on this computer nor begins with https.",
        ));
    }
    if needed("response_type")? != "code" {
        return Err(wrong("The program asked for another answer than a code."));
    }
    let code_challenge = needed("code_challenge")?;
    let is_hash = code_challenge.len() == 43
        && code_challenge
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if !is_hash || needed("code_challenge_method")? != "S256" {
        return Err(wrong(
            "The program has to prove that it is the one that began, with a code_challenge by S256.",
        ));
    }
    // A program that means another place would send the token there.
    let meant = one(query, "resource")?;
    let is_here = |meant: &String| meant.trim_end_matches('/') == resource(issuer);
    if !meant.as_ref().is_none_or(is_here) {
        return Err(wrong(
            "The program wants to be let in to another place than this one.",
        ));
    }
    let state = one(query, "state")?;
    if state
        .as_ref()
        .is_some_and(|state| state.len() > LONGEST_STATE)
    {
        return Err(wrong("The program sent more with you than Hallkeep keeps."));
    }
    Ok(Wants {
        client_id,
        redirect_address,
        state,
        code_challenge,
    })
}

impl Wants {
    fn kept(kept: &str) -> Result<Self, NotLetIn> {
        serde_json::from_str(kept)
            .map_err(|_| wrong("What the program wanted is not there any more."))
    }

    /// The address with an answer on it. It names who answers, so that a program that uses several
    /// does not take one's for another's (RFC 9207).
    fn answered(&self, issuer: &str, name: &str, value: &str) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.append_pair(name, value);
        if let Some(state) = &self.state {
            query.append_pair("state", state);
        }
        query.append_pair("iss", &authorizes_as(issuer));
        let joint = match self.redirect_address.split_once('?') {
            None => "?",
            Some((_, "")) => "",
            Some(_) => "&",
        };
        format!("{}{joint}{}", self.redirect_address, query.finish())
    }
}

impl<S: Clone + Send + Sync, R: ReadsAddresses> LettingIn<S, R> {
    async fn ask(&self, wants: &str) -> Result<Program, NotLetIn> {
        let wants = Wants::kept(wants)?;
        let address = address_of(&wants.client_id)?;
        let host = address.host_str().unwrap_or_default().to_owned();
        let document = self.reads.read(&wants.client_id).await;
        let document = document.map_err(|why| NotLetIn {
            detail: format!("Hallkeep asked {host} what this program is, and got no answer. {why}"),
            fix: "Nobody was let in. Try again in a moment. A program can always be given a key in place of this: \"hallkeep mcp\" uses one.".to_owned(),
        })?;
        let name = name_in(&document, &wants.client_id, &wants.redirect_address)?;
        let answers_at = match without_port(&wants.redirect_address) {
            Some(_) => None,
            None => url::Url::parse(&wants.redirect_address)
                .ok()
                .and_then(|address| address.host_str().map(str::to_owned)),
        };
        let all = [
            &name,
            &wants.client_id,
            &wants.redirect_address,
            &wants.code_challenge,
        ];
        Ok(Program {
            seen: text_hash(&format!("{all:?}")),
            name,
            host,
            address: wants.client_id,
            answers_at,
        })
    }
}

impl<S, R> LetsAgentsIn for LettingIn<S, R>
where
    S: AgentSignIns<Error: Into<Failure>> + Clone + 'static,
    R: ReadsAddresses,
{
    fn wants(&self, issuer: &str, query: &str) -> Result<String, NotLetIn> {
        let wants = read(issuer, query)?;
        serde_json::to_string(&wants).map_err(|_| wrong("What the program wants cannot be kept."))
    }

    async fn program(&self, wants: &str) -> Result<Program, NotLetIn> {
        let (found, own, wants) = (self.asked.about(wants), self.clone(), wants.to_owned());
        // In a task of its own: whoever loads the page and leaves ends nothing, or it would be asked again.
        let asked = tokio::spawn(async move {
            let found = found.get_or_init(|| own.ask(&wants)).await.clone();
            if found.is_err() {
                own.asked.not_for_long(&wants);
            }
            found
        });
        let gone = |_| wrong("Hallkeep could not find out what this program is.");
        asked.await.map_err(gone)?
    }

    async fn before(&self, by: &Acting, wants: &str) -> Result<Vec<LetIn>, Failure> {
        let wants = Wants::kept(wants).map_err(|_| Failure::Unavailable)?;
        let now = OffsetDateTime::now_utc();
        let before = self.storage.let_in_before(by, &wants.client_id, now).await;
        before.map_err(Into::into)
    }

    async fn let_in(
        &self,
        by: &Acting,
        issuer: &str,
        wants: &str,
        may: AgentMay,
        ends: Vec<AgentId>,
    ) -> Result<String, Failure> {
        let wants = Wants::kept(wants).map_err(|_| Failure::Unavailable)?;
        let address = address_of(&wants.client_id).map_err(|_| Failure::Unavailable)?;
        let new = |kind| {
            RandomToken::new(kind).map_err(|error| {
                tracing::error!("no agent could be let in: {error}");
                Failure::Fault
            })
        };
        let (code, key) = (new(TokenKind::Code)?, new(TokenKind::Key)?);
        let new = NewAgentSignIn {
            agent: agent_name(&address),
            role: match may {
                // It does what an auditor does, whoever let it in.
                AgentMay::Look => Role::Auditor,
                AgentMay::Change => most_for_agent(by.role()),
            },
            read_only: may == AgentMay::Look,
            client_id: wants.client_id.clone(),
            redirect_address: wants.redirect_address.clone(),
            code_challenge: wants.code_challenge.clone(),
            code: *code.hash().as_bytes(),
            // Nobody is ever told this key. The tokens stand for it.
            key: *key.hash().as_bytes(),
            ends,
        };
        let made = self
            .storage
            .let_agent_in(by, &new, OffsetDateTime::now_utc());
        made.await.map_err(Into::into)?;
        Ok(wants.answered(issuer, "code", code.expose()))
    }

    fn not_let_in(&self, issuer: &str, wants: &str) -> Result<String, NotLetIn> {
        let wants = Wants::kept(wants)?;
        Ok(wants.answered(issuer, "error", "access_denied"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUER: &str = "https://login.example.com";

    fn query(change: &[(&str, &str)]) -> String {
        let mut all = vec![
            ("response_type", "code"),
            ("client_id", "https://agent.example.com/client.json"),
            ("redirect_uri", "http://127.0.0.1:5000/callback"),
            (
                "code_challenge",
                "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            ),
            ("code_challenge_method", "S256"),
            ("resource", "https://login.example.com/mcp"),
            ("state", "a b&c"),
        ];
        for (name, value) in change {
            all.retain(|(there, _)| there != name);
            all.push((name, value));
        }
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.extend_pairs(all);
        query.finish()
    }

    #[test]
    fn what_a_program_wants_is_read_or_refused() {
        let wants = read(ISSUER, &query(&[])).unwrap();
        assert_eq!(wants.state.as_deref(), Some("a b&c"));
        for good in [
            ("resource", ""),
            ("resource", "https://login.example.com/mcp/"),
            ("state", ""),
            ("scope", "anything"),
        ] {
            assert!(read(ISSUER, &query(&[good])).is_ok(), "{good:?}");
        }
        let long = "a".repeat(1001);
        for bad in [
            ("response_type", "token"),
            ("response_type", ""),
            ("client_id", "my-agent"),
            ("client_id", ""),
            ("redirect_uri", "http://evil.example.com/"),
            ("redirect_uri", ""),
            ("code_challenge", ""),
            ("code_challenge", "short"),
            ("code_challenge_method", ""),
            ("code_challenge_method", "plain"),
            ("resource", "https://login.example.com"),
            ("resource", "https://other.example.com/mcp"),
            ("state", "a\r\nb"),
            ("state", long.as_str()),
        ] {
            assert!(read(ISSUER, &query(&[bad])).is_err(), "{bad:?}");
        }
        let twice = format!("{}&client_id=https://other.example.com/a", query(&[]));
        assert!(read(ISSUER, &twice).is_err());
    }

    #[test]
    fn the_answer_says_who_gives_it() {
        let mut wants = read(ISSUER, &query(&[])).unwrap();
        assert_eq!(
            wants.answered(ISSUER, "code", "hk_code_x"),
            "http://127.0.0.1:5000/callback?code=hk_code_x&state=a+b%26c&iss=https%3A%2F%2Flogin.example.com%2Fmcp"
        );
        wants.state = None;
        wants.redirect_address = "https://agent.example.com/a?b=c".to_owned();
        assert_eq!(
            wants.answered(ISSUER, "error", "access_denied"),
            "https://agent.example.com/a?b=c&error=access_denied&iss=https%3A%2F%2Flogin.example.com%2Fmcp"
        );
    }
}

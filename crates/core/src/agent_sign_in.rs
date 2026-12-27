//! An agent that a person lets in with a sign-in of their own, in place of giving it a key (ticket 17).
//!
//! The program that they use sends them here, they say what it may do, and it is an agent from then on,
//! with a key of its own that goes back to them. Nobody ever sees that key: the program holds tokens
//! that stand for it and work nowhere but where agents speak MCP. So what holds for the keys of agents
//! holds for it too: approval, the audit log, whoever it goes back to, and its end.

use std::future::Future;

use time::{Duration, OffsetDateTime};

use crate::{Acting, AgentId, Failure, Key, Role, Storage};

/// After this the person has to let it in again.
pub const AGENT_SIGN_IN_LASTS: Duration = Duration::days(30);
/// How many of one person work at once in an organization. The oldest ends when there is another.
pub const MOST_AGENT_SIGN_INS: u16 = 10;
/// How long the program has to exchange its code.
pub const AGENT_CODE_LASTS: Duration = Duration::minutes(1);
pub const AGENT_TOKEN_LASTS: Duration = Duration::hours(1);

/// The most that an agent may do that was let in like this. Who the owners are is never for it.
pub fn most_for_agent(own: Role) -> Role {
    own.min(Role::Admin)
}

/// All of it was shown to the person who said yes. The hashes are of what only the program gets, but
/// for that of the key, which nobody does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAgentSignIn {
    /// A short name, to which something is added so that it is the only one.
    pub agent: String,
    pub role: Role,
    pub read_only: bool,
    /// Who the program says it is, and where it is answered.
    pub client_id: String,
    pub redirect_address: String,
    pub code_challenge: String,
    pub code: [u8; 32],
    pub key: [u8; 32],
    /// Those of the same program and person that end with it.
    pub ends: Vec<AgentId>,
}

/// A token that an agent was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentToken {
    /// It stands for the key with this hash.
    Works([u8; 32]),
    /// Its hour is over, and its program has to get the next.
    RanOut,
}

/// An agent that a person let in and that works still.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LetIn {
    pub agent: AgentId,
    pub at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
}

/// What a program sends to get its first tokens.
#[derive(Clone, Copy, Debug)]
pub struct AgentCode<'a> {
    pub code: [u8; 32],
    pub client_id: &'a str,
    pub redirect_address: &'a str,
    /// Made of the verifier that it sent.
    pub code_challenge: &'a str,
}

/// The hashes of new tokens.
#[derive(Clone, Copy, Debug)]
pub struct AgentTokens {
    pub access: [u8; 32],
    pub refresh: [u8; 32],
}

/// Why a program gets no tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentTokenRefused {
    Unknown,
    /// Its time is over, or somebody ended it.
    Over,
    /// The code or the refresh token was used before. Somebody else may have it, so the agent ended.
    UsedTwice,
    OtherProgram,
    RedirectAddress,
    Verifier,
}

pub trait AgentSignIns: Storage {
    /// Those that this person let in before from the same program, the last first. It can be the same
    /// program on another computer, which nobody can tell.
    fn let_in_before(
        &self,
        by: &Acting,
        client_id: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<LetIn>, Self::Error>> + Send;

    /// Makes the agent with its key. Only for a person, up to their own role and to
    /// [`most_for_agent`]. When it may change something their sign-in has to be a recent one.
    fn let_agent_in(
        &self,
        by: &Acting,
        new: &NewAgentSignIn,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Key, Self::Error>> + Send;

    /// Uses the code up.
    fn agent_code(
        &self,
        sent: AgentCode<'_>,
        tokens: AgentTokens,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Result<(), AgentTokenRefused>, Self::Error>> + Send;

    /// Gives new tokens for a refresh token. The next one is made of a salt with `next`: `salt`, or the
    /// one that is given back when the program asks again because the answer was lost.
    fn refresh_agent(
        &self,
        refresh: [u8; 32],
        client_id: &str,
        access: [u8; 32],
        salt: [u8; 32],
        next: impl Fn(&[u8; 32]) -> [u8; 32] + Send + Sync,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Result<[u8; 32], AgentTokenRefused>, Self::Error>> + Send;

    /// What an access token stands for. None when there is none like it.
    fn key_of_token(
        &self,
        access: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<AgentToken>, Self::Error>> + Send;
}

/// A program that sent somebody here to be let in, as far as it can be known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// What it calls itself. Anybody can write anything there, so it is short, and has nothing in it that
    /// ends a quote or cannot be seen.
    pub name: String,
    /// The host at which that was read. Nobody else can say that they are there.
    pub host: String,
    /// The whole address of it. Where everybody can put a file, the host alone says nothing.
    pub address: String,
    /// Where the answer goes. None for a program on the computer in front of the person.
    pub answers_at: Option<String>,
    /// The hash of all of it, so that a yes is to what was shown.
    pub seen: String,
}

/// Why a program is not let in. The words are for the person who came from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotLetIn {
    pub detail: String,
    pub fix: String,
}

/// What the page needs that asks a person whether to let a program in. The protocol is that of `mcp`,
/// so it reads what a program wants and makes the answer to it.
pub trait LetsAgentsIn: Clone + Send + Sync + 'static {
    /// Reads what the program sent a person here with, for the page to keep. It has asked nobody yet.
    fn wants(&self, issuer: &str, query: &str) -> Result<String, NotLetIn>;

    /// Asks the program's own host about it, once for each `wants`.
    fn program(&self, wants: &str) -> impl Future<Output = Result<Program, NotLetIn>> + Send;

    /// Those of the same program that work for this person already.
    fn before(
        &self,
        by: &Acting,
        wants: &str,
    ) -> impl Future<Output = Result<Vec<LetIn>, Failure>> + Send;

    /// Makes the agent, ends those of the same program that they chose, and gives the address that takes
    /// the person back.
    fn let_in(
        &self,
        by: &Acting,
        issuer: &str,
        wants: &str,
        may: AgentMay,
        ends: Vec<AgentId>,
    ) -> impl Future<Output = Result<String, Failure>> + Send;

    /// The address that takes a person back who said no.
    fn not_let_in(&self, issuer: &str, wants: &str) -> Result<String, NotLetIn>;
}

/// What the person lets it do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentMay {
    Look,
    /// Whatever they may do themselves, up to [`most_for_agent`].
    Change,
}

/// The hash of the key of whoever calls, found out by another part of this program before it asks the
/// API, and counted among what they may ask. It is no header and nothing that anybody can send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WithKey(pub [u8; 32]);

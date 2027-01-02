//! An organization's outside logins, as an admin sets them up and turns them on and off (tickets 44 and 45). Trying one is a
//! page of its own: that takes a person with a browser.

use axum::http::Method;
use hallkeep_config::values::uuid;
use hallkeep_core::{
    Acting, Actor, AgentId, AppId, Before, GOOGLE_COMPANY, InTry, KnownServer, LetsIn,
    MOST_OUTSIDE_LOGINS, MOST_SHOWN, MOST_THEIR_CERTIFICATES, Made, MembershipId, NewOutsideLogin,
    OnlyIf, OutsideKind, OutsideLetIn, OutsideLoginChange, OutsideLoginFailure, OutsideLoginId,
    OutsideLoginSettings, Permission, SamlHistory, SamlSetup, SealedOutsideSecret, Spot,
    TakenBecause, TheirCertificate, TheirSaml, TheirSamlChange, Thing, ToCustomers, TurnOnOutside,
    WantedOutsideLogin, WhoSet, host_in, outside_returns_to, outside_saml_answers_at,
    outside_saml_id, outside_tried_at, shown_fingerprint, turns_writing,
};
use hallkeep_keys::outside_secret_place;
use hallkeep_outside::{
    Fault as Unfit, Kind, Login, Secret, WHOEVER_RUNS_IT, found_at, they_learn, who_could_come,
    who_joins,
};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::approvals::{AgentShown, words};
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, each, flag, text, wrong};
use crate::plans::words::{listed, quoted};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route, no_version};
use crate::saml::{CertificateShown, LONGEST_METADATA_BODY, MetadataToRead, sent_metadata};
use crate::shown::{ActorShown, Note, Short, Who};
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "outside_login",
    "The id of one of the organization's outside logins, from `GET .../outside-logins`.",
)];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/outside-logins",
            "list_outside_logins",
            "Lists the organization's outside logins, and says of each kind what it brings before there is one.",
            Permission::Read,
            Shape::of::<OutsideLoginsShown>(),
            list,
        )
        .more("An outside login is another login server whose word for who somebody is the organization takes, such as Google. It is set up and tried, and then an owner turns it on. With SAML it can only be tried in this version. The secret is never shown."),
        Route::inside(
            Method::POST,
            "/outside-logins",
            "add_outside_login",
            "Adds an outside login, which is turned off.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            add,
        )
        .more("The other server wants the return address before it gives out a client ID, so add the login without one, enter `return_address` there, and give `client_id` and `client_secret` with `PATCH`. It is the same with SAML: give the other server `saml.our_id`, where our metadata is, and then set `issuer` and `saml` here. Then a person with a role that may change the organization opens `try_address` in their browser and goes there and back with an account of their own. An agent cannot do that.")
        .takes::<OutsideLoginToAdd>()
        .creates()
        .tells_version(),
        Route::inside(
            Method::POST,
            "/outside-logins/metadata",
            "read_outside_login_metadata",
            "Shows what the metadata of another login server says, and saves nothing.",
            Permission::ChangeOrganization,
            Shape::of::<TheirMetadataShown>(),
            metadata,
        )
        .more("For a login by SAML. Nothing shows that it is your own server's, and whoever wrote it could come in as anybody who uses the login. So look at `sign_in_host` first, then set the login up with what is here. An address is asked once, by Hallkeep itself, over https and in public networks, unless whoever runs it allows others.")
        .takes::<MetadataToRead>()
        .longest(LONGEST_METADATA_BODY),
        Route::inside(
            Method::GET,
            "/outside-logins/{outside_login}",
            "get_outside_login",
            "Shows an outside login, without its secret.",
            Permission::Read,
            Shape::of::<OutsideLoginShown>(),
            one,
        )
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/outside-logins/{outside_login}",
            "change_outside_login",
            "Changes an outside login. Whatever changes who is believed or who may come has to be tried again.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            change,
        )
        .more("Which server it is never changes, since another one has other people: add another login for it. With SAML it is said once, in `issuer`. While people sign in by it, whom it lets in stays as it is, and so do `client_id`, `only_domain` and `only_with`. Another secret takes an owner then, as turning it on does. With SAML, so does another certificate or another address where people sign in, also while the login is off and somebody is connected to it: whoever has the key to a certificate can come in as anybody who is connected. An agent asks for these and waits for an owner, also where agents wait for nothing else. `saml.certificates` is all that there are to be, so a new one goes in beside the one that the server uses now. While the login is on, `If-Match` has to be there for it, since the list takes the place of what is there. That ends nobody's sign-in, and nobody can try the new one before the server uses it. An owner or an admin takes one away, and says why with `saml.taken_because`. None goes if no owner could come in afterwards: nobody came in by one that stays, no owner tried it, and none has another way in. Another address signs everybody out who came in by the login, and so does a key that somebody else may have. Apps are told nothing: somebody who is in one stays there until it asks again.")
        .takes::<OutsideLoginToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::DELETE,
            "/outside-logins/{outside_login}",
            "remove_outside_login",
            "Removes an outside login, with its secret.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            remove,
        )
        .more("The answer is the login as it was. One that is made again has another return address. It is turned off first, and closed to the customers of every app. Those of yours who are connected to it lose this way in, and their accounts stay written down to them without it, so that whoever has left is known again. An account is known by the login that it was connected by last: whoever had connected theirs by another login at the same server before is not known there either, and connects it again. An agent that it let in goes on and can no longer be found by it: end it first with `turn-off` and `end_agents`. What the customers' people connected goes with it for good, also when a login like it is made again, and you are not told whether there was any. An agent waits for a person, who reads what goes, for each login at Google or GitHub, and for any other that somebody is connected to or that let an agent in.")
        .versioned(),
        Route::inside(
            Method::POST,
            "/outside-logins/{outside_login}/turn-on",
            "turn_on_outside_login",
            "Turns an outside login on, so that people sign in by it.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            turn_on,
        )
        .more("Whoever runs the other server can come in from then on as anybody who is connected to it, an owner too. So only an owner turns it on, who signed in within the last 15 minutes by something of their own. An agent asks for it and waits for an owner, also where agents wait for nothing else. Somebody has to have tried it since it was last changed. The sign-in rules take an outside login from then on, and may not ask for a second step while one is on: nobody who comes by it is asked for one. With `lets_in` set to `everybody`, anybody whose account it takes joins without an invitation from then on, as a plain member with no role, group or app. `If-Match` has to be there: whoever turns it on answers for it as they read it. With SAML that is each certificate and the address where people sign in, with who set it and when. The last try has to be their own, or an owner's when an agent asks. A certificate that did not sign it, and has not the key of the one that did, is taken out before or named in `kept_certificates`. Where the server called whoever tried it by an email address, it is refused until whoever turns it on says that an address never goes to somebody else there, or that they take them out here first (`names_are_addresses`). Reading SAML is new here, and nobody from outside has audited it.")
        .takes::<TurnOnSent>()
        .at_a_version_only()
        .tells_version(),
        Route::inside(
            Method::POST,
            "/outside-logins/{outside_login}/turn-off",
            "turn_off_outside_login",
            "Turns an outside login off at once, for everybody.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            turn_off,
        )
        .more("Whoever is signed in by it alone is asked to sign in again, and when no other is on, the sign-in rules take no outside login any more. Apps are told nothing: somebody who is in one stays there until it asks again. The agents that it let in go on, unless they are named in `end_agents`, which takes a role that may manage agents. `GET .../outside-logins/{outside_login}/let-in` lists them, before and afterwards. When the other server may have been broken into, turn it off first and read that then. One that is off stays off.")
        .takes::<TurnOffSent>(),
        Route::inside(
            Method::PUT,
            "/outside-logins/{outside_login}/customers-of/{app}",
            "open_outside_login_to_customers",
            "Opens an outside login at Google or GitHub to the customers of an app.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            open_to_customers,
        )
        .more("People of the organizations that were made for the app can then connect an account of their own there and sign in by it, and whoever signs up to the app can bring one. A customer that is made from then on takes it in its sign-in rules, as `outside_login_of_app`. One that was there before adds it to its rules itself, also the one that people sign up into, and each can take it out. You are not told who comes by it. The login has to be on, and keeps letting in your own people as before. One whose address somebody typed is never opened: whoever runs that server could come in as anybody there. That is also why each of the two is opened only once somebody tried that it hands out nothing for a code with another return address than its own: until then the answer is `outside_login_kind_not_tried`, and a customer adds a login of its own. An agent waits for a person."),
        Route::inside(
            Method::DELETE,
            "/outside-logins/{outside_login}/customers-of/{app}",
            "close_outside_login_to_customers",
            "Closes an outside login to the customers of an app at once.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            close_to_customers,
        )
        .more("Whoever is signed in there by it alone is asked to sign in again, by something of their own. What they have connected counts again once it is open again."),
        Route::inside(
            Method::GET,
            "/outside-logins/{outside_login}/let-in",
            "get_outside_login_let_in",
            "Shows whom an outside login let in, and the agents that go on without it.",
            Permission::ChangeOrganization,
            Shape::of::<LetInShown>(),
            let_in,
        )
        .more("It says the same while the login is on and when it is off. What else somebody has to sign in with is theirs, and only counted here. Whoever came in by it may also have invited somebody or made them an admin: that is in the audit log."),
    ]
}

/// What an owner can do where the rules ask for a second step and a login is to be on.
pub const WITHOUT_A_SECOND_STEP: &str = "A passkey is two steps in one. So let the rules take \"passkey\" as the only one of the \"methods\" that is people's own, with \"second_step\" false, by \"PATCH /api/v1/organizations/{organization}/rules\". Whoever has no passkey makes one first. Whether somebody shows a second step who comes by the other login is up to its server.";

/// Which server says who somebody is.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = OutsideLoginKind, example = "google")]
enum KindShown {
    Google,
    #[serde(rename = "github")]
    GitHub,
    /// Any other that speaks OpenID Connect, by its issuer.
    OpenId,
    /// Any that speaks SAML, by its issuer.
    Saml,
}

/// Whom it brings in.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = OutsideLoginLetsIn, example = "here_or_invited")]
enum LetsInShown {
    /// People who are here already, or who were invited.
    HereOrInvited,
    /// Whoever comes by it. Not for GitHub, nor for Google without `only_domain`: everybody has an account there.
    Everybody,
}

/// A claim that the other server has to have signed, with this text, or nobody comes in.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginOnlyWith)]
struct OnlyWithShown {
    /// One that only the admin of the other server sets. Those that people write themselves are refused.
    #[schema(max_length = 2048, example = "department")]
    claim: String,
    #[schema(max_length = 2048, example = "sales")]
    is: String,
}

/// The organization's outside logins.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLogins)]
struct OutsideLoginsShown {
    /// Oldest first.
    logins: Vec<OutsideLoginShown>,
    /// What to know of each kind before one is added.
    kinds: Vec<KindTold>,
}

/// What a kind of outside login brings, before there is one.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginKindTold)]
struct KindTold {
    kind: KindShown,
    /// What the other server learns by it.
    #[schema(example = "It learns when your people sign in with it, and from where.")]
    they_learn: String,
    /// Whose accounts can come as far as the door, unless it is narrowed.
    #[schema(example = "Everybody with a Google account.")]
    who_could_come: String,
    /// What whoever runs the other server can do.
    #[schema(example = "Whoever runs that server can come in as anybody here who uses it.")]
    whoever_runs_it: &'static str,
    /// Where the client ID and the secret come from, or with SAML what to enter there.
    #[schema(example = "In the Google Cloud console, under Clients.")]
    found_at: &'static str,
}

/// An outside login, without its secret.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLogin)]
struct OutsideLoginShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    kind: KindShown,
    /// The other server by its own name for itself, letter for letter. Null for Google and GitHub, and with SAML until
    /// it is set.
    #[schema(required = true, example = json!(null))]
    issuer: Option<String>,
    /// What it is called on the button.
    #[schema(example = "Google")]
    title: String,
    /// What to enter at the other server before it gives out a client ID. With SAML, where it sends its answers.
    #[schema(
        example = "https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
    )]
    return_address: String,
    /// The page on which a person tries it.
    #[schema(
        example = "https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
    )]
    try_address: String,
    /// Null until the other server has given one out.
    #[schema(required = true, example = "hallkeep")]
    client_id: Option<String>,
    #[schema(example = true)]
    has_secret: bool,
    /// Google only: the domain whose accounts alone come in. Null for everybody with a Google account.
    #[schema(required = true, example = "northwind.example")]
    only_domain: Option<String>,
    /// Another server only.
    #[schema(required = true)]
    only_with: Option<OnlyWithShown>,
    lets_in: LetsInShown,
    /// What only a login by SAML has. Null for the others.
    #[schema(required = true)]
    saml: Option<BySamlShown>,
    /// Whether people sign in by it.
    #[schema(example = false)]
    enabled: bool,
    /// The apps to whose customers it is open.
    customers_of: Vec<Short>,
    /// Whose accounts can come as far as the door, in words.
    #[schema(example = "Everybody with an account of northwind.example at Google.")]
    who_could_come: String,
    /// When somebody went there and came back with all of it as it is now. Null when nobody did since it was last
    /// changed.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime, required = true, example = "2027-01-10T12:00:00Z")]
    tried_at: Option<OffsetDateTime>,
    /// Who last changed what counts of it. Only where one login is asked for, to whoever may read the audit log, and
    /// as far as that log goes back.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    set_up_by: Option<ActorShown>,
    /// Who tried it since. Given as `set_up_by` is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    tried_by: Option<ActorShown>,
    /// Goes up with each change. Send it as `If-Match` with a change that rests on what you read.
    #[schema(example = 3)]
    version: i64,
    /// What is to be done.
    notes: Vec<Note>,
    /// Only in the answer that took a certificate away since others may have its key: the other logins that still have
    /// one with that key. Left out when they could not be read, which a note says then. Where a person had to allow it
    /// first, the approval says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    key_still_at: Option<Vec<KeyStillAt>>,
}

/// What both sides of a login by SAML know of each other.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginSaml)]
struct BySamlShown {
    /// What Hallkeep is called at the other server, for this login alone. Our metadata is at the same address, and many
    /// servers read it from there. Where it asks for one thing at a time, `return_address` is where answers go.
    #[schema(
        example = "https://login.example.com/outside/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
    )]
    our_id: String,
    /// Where people sign in at the other server. Null until it is set.
    #[schema(required = true, example = "https://sso.northwind.example/sign-in")]
    sign_in_address: Option<String>,
    /// Its host alone, which says whose it is.
    #[schema(required = true, example = "sso.northwind.example")]
    sign_in_host: Option<String>,
    /// When it was set.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime, required = true, example = "2027-01-10T12:00:00Z")]
    sign_in_set_at: Option<OffsetDateTime>,
    /// Who set it. Null until it is set.
    #[schema(required = true)]
    sign_in_set_by: Option<ActorShown>,
    /// Of an agent: who said yes to it, or otherwise whose key it had.
    #[schema(required = true)]
    sign_in_set_on_word_of: Option<Who>,
    /// True when it was set since the login was last turned on, or that never was.
    #[schema(example = false)]
    sign_in_is_new: bool,
    /// The attribute that holds the email address of whoever comes, by the name that the other server gives it.
    #[schema(required = true, example = "mail")]
    address_attribute: Option<String>,
    /// The one that holds their name.
    #[schema(required = true, example = "displayName")]
    name_attribute: Option<String>,
    /// What answers are taken by, the oldest first. Whoever has the key to one of them can come in as anybody who uses
    /// this login.
    certificates: Vec<TheirCertificateShown>,
    /// The last try of the login as it is now. Whoever turns it on has to have made it. Null when nobody tried it since
    /// it was changed.
    #[schema(required = true)]
    last_try: Option<LastTryShown>,
    /// Since when it is on, or was the last time.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime, required = true, example = json!(null))]
    turned_on_at: Option<OffsetDateTime>,
    /// Who set the address or a certificate, or whose word it was. Look at them before you turn it on: whoever has the
    /// key to a certificate can come in as anybody who is connected, an owner too.
    people: Vec<SetterShown>,
}

/// Somebody went to the other server and came back.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginLastTry)]
struct LastTryShown {
    #[schema(required = true)]
    by: Option<Who>,
    /// The fingerprint of the certificate that signed.
    #[schema(example = "AB:CD:EF")]
    certificate: String,
    /// The server called them by an email address. That can go to somebody else one day, who then comes in as the
    /// person before them. So whoever turns the login on is asked about it.
    #[schema(example = false)]
    name_is_address: bool,
}

/// Who has set something of a login by SAML.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginSetter)]
struct SetterShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Robin Vega")]
    name: String,
    /// None where their name was taken out after they left.
    #[schema(required = true, example = "robin@example.com")]
    address: Option<String>,
    /// When they left the organization. None while they belong here. Whoever left may still have the key of a
    /// certificate that they added, and whoever has it can come in as anybody who is connected.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(required = true, value_type = Option<String>, format = DateTime, example = json!(null))]
    left_at: Option<OffsetDateTime>,
    /// What they were called in the last 30 days, the last first.
    #[schema(example = json!([]))]
    names_before: Vec<String>,
    /// The addresses that they had in the last 30 days.
    #[schema(example = json!([]))]
    addresses_before: Vec<String>,
    /// Whether it is whoever asks.
    #[schema(example = false)]
    is_you: bool,
}

/// Another login that has a certificate with a key that others may have.
#[derive(Clone, Serialize, ToSchema)]
#[schema(as = OutsideLoginKeyStillAt)]
pub(crate) struct KeyStillAt {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Dentists")]
    title: String,
    /// Whether people sign in by it, so that whoever has the key can too.
    #[schema(example = true)]
    enabled: bool,
    /// The fingerprints of its certificates with that key. They can be others than the one that went elsewhere.
    #[schema(example = json!(["AB:CD:EF"]))]
    certificates: Vec<String>,
}

/// A certificate that the other server signs with.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginCertificate)]
struct TheirCertificateShown {
    /// SHA-256 over it, by which one is told from another.
    #[schema(example = "AB:CD:EF")]
    fingerprint: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2032-01-09T12:00:00Z")]
    ends_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime, required = true, example = "2027-01-10T12:00:00Z")]
    added_at: Option<OffsetDateTime>,
    #[schema(required = true)]
    added_by: Option<ActorShown>,
    /// Of an agent: who said yes to it, or otherwise whose key it had.
    #[schema(required = true)]
    added_on_word_of: Option<Who>,
    /// True when it was added since the login was last turned on, or that never was.
    #[schema(example = false)]
    is_new: bool,
    /// What the last try shows of it. Null when nobody tried the login since it was changed.
    #[schema(required = true)]
    in_last_try: Option<InTryShown>,
    /// The fingerprints of the others that have its key. With `key_may_be_known` they go when it does.
    #[schema(example = json!([]))]
    same_key_as: Vec<String>,
    /// It says that it may sign other certificates (`CA:TRUE`). Many servers say so of their own. When it is an
    /// authority's, take it out: whoever has the authority's key comes in by it too.
    #[schema(example = false)]
    is_authority: bool,
    /// When an answer was last taken by it, in anybody's try too. That shows nothing for a certificate. Null when none ever was.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime, required = true, example = json!(null))]
    last_signed_at: Option<OffsetDateTime>,
    /// Whether that shows that it is the server's: somebody came in by it, or an owner tried it. False when it never
    /// signed, or when it was last an admin's own try. When a certificate is `replaced`, one of these has to stay that
    /// signed after it, where the owners would have no other way in.
    #[schema(example = false)]
    signs_people_in: bool,
    /// Somebody said here that others may have its key, when one with that key was taken away at another login. This
    /// login goes on taking answers by it, so take it away too, with `key_may_be_known`.
    #[schema(example = false)]
    key_may_be_known: bool,
}

/// What a try shows of a certificate.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[schema(as = OutsideLoginCertificateTried, example = "signed")]
#[serde(rename_all = "snake_case")]
enum InTryShown {
    /// It signed.
    Signed,
    /// Another one with the same key signed.
    SameKey,
    /// Nothing, so nothing shows that it is that server's.
    Nothing,
}

/// How to turn it on.
#[derive(ToSchema)]
#[schema(as = OutsideLoginTurnOn, example = json!({}))]
#[allow(dead_code, reason = "it describes what `turn_on` reads")]
struct TurnOnSent {
    /// Of a login by `saml`: the fingerprints of those certificates that stay though they did not sign the last try, and
    /// have not the key of the one that did. Take the others out before.
    #[schema(max_items = 10, nullable = false)]
    kept_certificates: Option<Vec<String>>,
    /// Of a login by `saml` whose `last_try` has `name_is_address`: true says that you make sure that an address never
    /// goes to somebody else, or take whoever had it out here first.
    #[schema(nullable = false, example = false)]
    names_are_addresses: Option<bool>,
}

/// What the metadata of another login server says that a login by SAML needs.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginMetadata)]
struct TheirMetadataShown {
    /// What it calls itself.
    #[schema(example = "https://sso.northwind.example/metadata")]
    issuer: String,
    #[schema(example = "https://sso.northwind.example/sign-in")]
    sign_in_address: String,
    /// Look at this: is it your company's?
    #[schema(example = "sso.northwind.example")]
    sign_in_host: String,
    /// Those that it says it signs with.
    certificates: Vec<InMetadataShown>,
}

/// A certificate in the metadata of another login server.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginMetadataCertificate)]
struct InMetadataShown {
    #[serde(flatten)]
    certificate: CertificateShown,
    /// Somebody said here that others may have its key. No login of the organization takes it anew, so leave it out of
    /// what you send: with it, the others are refused too.
    #[schema(example = false)]
    key_may_be_known: bool,
}

/// What to do beside turning it off.
#[derive(ToSchema)]
#[schema(as = OutsideLoginTurnOff, example = json!({}))]
#[allow(dead_code, reason = "it describes what `turn_off` reads")]
struct TurnOffSent {
    /// Agents to end in the same step, by their ids. When one of them cannot be ended, nothing is done, and the login
    /// stays on.
    #[schema(max_items = 100, nullable = false)]
    end_agents: Option<Vec<Uuid>>,
}

/// Whom an outside login let in, and what goes on without it.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginLetIn)]
struct LetInShown {
    people: PeopleLetIn,
    /// Who is connected, the last one first, and no more than 100.
    connected: Vec<ConnectedShown>,
    /// How many agents go on of which a key was made by somebody who had come in by it, or with such a key.
    #[schema(example = 0)]
    agents_in_all: u64,
    /// Those, the newest first, and no more than 100.
    agents: Vec<AgentShown>,
}

/// Of those who are connected to an outside login, how many could sign in without it.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginPeople)]
struct PeopleLetIn {
    #[schema(example = 12)]
    connected: u64,
    /// Of them, who joined or came back within the last seven days. They are in none of the other counts, since what
    /// somebody new has set up would tell whether they were here before.
    #[schema(example = 1)]
    joined_lately: u64,
    /// Of the others, who have not said here that their address is theirs. They are in none of the counts below.
    #[schema(example = 0)]
    address_not_said: u64,
    /// They get in without it, and have to set something up first, such as a second step.
    #[schema(example = 3)]
    sets_up: u64,
    /// Nothing else that they have gets them in, so they need a recovery.
    #[schema(example = 2)]
    no_way: u64,
}

/// Somebody who is connected to an outside login.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginConnected)]
struct ConnectedShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    member: Uuid,
    #[schema(example = "Robin Vega")]
    name: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T12:00:00Z")]
    connected_at: OffsetDateTime,
}

/// An outside login to add.
#[derive(ToSchema)]
#[schema(example = json!({ "kind": "google", "only_domain": "northwind.example" }))]
#[allow(dead_code, reason = "it describes what `add` reads")]
struct OutsideLoginToAdd {
    kind: KindShown,
    /// What the other server calls itself, letter for letter. Needed for `open_id`. With `saml` it can be given later,
    /// and once. No other kind has it.
    #[schema(max_length = 2048, nullable = false)]
    issuer: Option<String>,
    /// What it is called on the button. Without it, the server's name. Needed for `saml`.
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    #[schema(max_length = 2048, nullable = false)]
    client_id: Option<String>,
    /// It is kept sealed, and never shown again.
    #[schema(max_length = 2048, nullable = false)]
    client_secret: Option<String>,
    /// Google only: the domain of your company's accounts there. Without it, everybody with a Google account can
    /// come as far as the door.
    #[schema(max_length = 253, nullable = false)]
    only_domain: Option<String>,
    /// Another server only.
    #[schema(nullable = false)]
    only_with: Option<OnlyWithShown>,
    /// Without it, `here_or_invited`.
    #[schema(nullable = false)]
    lets_in: Option<LetsInShown>,
    /// For `saml` alone.
    #[schema(nullable = false)]
    saml: Option<BySamlToSet>,
}

/// What Hallkeep has to know of a server that speaks SAML. `POST .../outside-logins/metadata` reads all but the two
/// attributes from what that server says of itself.
#[derive(ToSchema)]
#[schema(as = OutsideLoginSamlToSet)]
#[allow(dead_code, reason = "it describes what `add` and `change` read")]
struct BySamlToSet {
    /// Where people sign in there, by redirect. It begins with https://.
    #[schema(max_length = 1024, nullable = false)]
    sign_in_address: Option<String>,
    /// All that it signs with, and no others: each in PEM, or by its fingerprint when the login has it already. Take
    /// them from the server's own settings, not from a message.
    #[schema(max_items = 10, nullable = false)]
    certificates: Option<Vec<String>>,
    /// The attribute that holds the email address of whoever comes. Null for none.
    #[schema(max_length = 256)]
    address_attribute: Option<String>,
    /// The one that holds their name. Null for none.
    #[schema(max_length = 256)]
    name_attribute: Option<String>,
    /// Why some of the certificates that were there are not in the list. Needed while people sign in by the login or
    /// somebody is connected to it, and nothing is taken for granted.
    #[schema(nullable = false)]
    taken_because: Option<TakenBecauseSent>,
}

/// Why a certificate is taken away.
#[derive(ToSchema)]
#[schema(as = OutsideLoginCertificateTaken, rename_all = "snake_case", example = "replaced")]
#[allow(dead_code, reason = "it describes what `change` reads")]
enum TakenBecauseSent {
    /// The other server uses another one now. Nobody is signed out, and nothing that this one signed counts from then
    /// on.
    Replaced,
    /// Somebody else may have its key. Each certificate with that key goes with it, and no login of the organization
    /// takes one with that key anew: nobody can take that back. Another login that has one already keeps it, and is
    /// named in the answer. Whoever came in by the login has to sign in again. Apps are told nothing: somebody who is in one stays there until it asks again.
    KeyMayBeKnown,
}

/// What to change of an outside login.
#[derive(ToSchema)]
#[schema(example = json!({ "client_id": "hallkeep", "client_secret": "..." }))]
#[allow(dead_code, reason = "it describes what `change` reads")]
struct OutsideLoginToChange {
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    /// For `saml` alone, and once: what the other server calls itself, letter for letter.
    #[schema(max_length = 2048, nullable = false)]
    issuer: Option<String>,
    /// Another one than before sets `lets_in` of an `open_id` login back to `here_or_invited`, unless you send that too:
    /// some servers call the same person otherwise for each client, so nobody whose membership ended is known again.
    #[schema(max_length = 2048, nullable = false)]
    client_id: Option<String>,
    /// It is kept sealed, and never shown again.
    #[schema(max_length = 2048, nullable = false)]
    client_secret: Option<String>,
    /// Google only. Null opens it to everybody with a Google account.
    #[schema(max_length = 253)]
    only_domain: Option<String>,
    /// Another server only. Null opens it to everybody with an account there.
    only_with: Option<OnlyWithShown>,
    #[schema(nullable = false)]
    lets_in: Option<LetsInShown>,
    /// For `saml` alone.
    #[schema(nullable = false)]
    saml: Option<BySamlToSet>,
}

fn shown<S>(call: &Call<S>, login: OutsideLoginSettings) -> OutsideLoginShown {
    let organization = call.organization();
    let mut notes = Vec::new();
    let path = format!(
        "/api/v1/organizations/{organization}/outside-logins/{}",
        login.id
    );
    notes.push(if login.on {
        Note::new(
            "others_are_believed",
            "Whoever runs its server can come in as anybody who is connected to it, an owner too.",
            format!("If that server may have been broken into, send \"POST {path}/turn-off\" first and look into it then."),
        )
    } else if login.kind.saml().is_some() {
        Note::new(
            "is_off",
            "Nobody signs in by it.",
            format!("An owner tries it at \"try_address\", reads what \"saml\" says of each certificate and of the address where people sign in, and turns it on with \"POST {path}/turn-on\"."),
        )
    } else {
        Note::new(
            "is_off",
            "Nobody signs in by it.",
            format!("Once somebody has tried it, an owner turns it on with \"POST {path}/turn-on\"."),
        )
    });
    if !login.on && login.kind.saml().is_some() {
        notes.push(Note::new(
            "not_audited",
            words::NOT_AUDITED,
            "If that server can do OpenID Connect, add a login of the kind \"open_id\" instead.",
        ));
    }
    let at = format!("\"PATCH {path}\"");
    let is_open = login.lets_in == LetsIn::Everybody;
    if login.on || is_open {
        let only = login.only.as_ref().map(|only| quoted(&only.in_a_line()));
        let fix = match (is_open, login.on) {
            (false, _) => "Nothing is to be done about that.".to_owned(),
            (true, true) => format!(
                "To let in only people who are here or invited, turn it off with \"POST {path}/turn-off\" and set \"lets_in\" with {at}."
            ),
            (true, false) => format!(
                "To let in only people who are here or invited, set \"lets_in\" with {at} before it is turned on."
            ),
        };
        let who = who_joins(login.lets_in.as_str(), only.as_deref());
        notes.push(Note::new("who_joins", who, fix));
    }
    if let OutsideKind::Saml(server) = &login.kind {
        notes.extend(to_do(server, &login, &at, call.now));
    } else if login.client_id.is_none() || !login.has_secret {
        notes.push(Note::new(
            "client_missing",
            "The client ID or the secret that the other server gives out is not here yet.",
            format!("{} Then give both with {at}.", found_at(&login.kind)),
        ));
    } else if login.tried_at.is_none() {
        notes.push(not_tried());
    }
    let only = login.only.as_ref();
    let who_could_come = who_could_come(&login.kind, only);
    let origin = &call.issuer;
    let issuer = login.kind.issuer().map(str::to_owned);
    let return_address = match login.kind {
        OutsideKind::Saml(_) => outside_saml_answers_at(origin, login.id),
        _ => outside_returns_to(origin, login.id),
    };
    let (kind, saml) = match login.kind {
        OutsideKind::Google => (KindShown::Google, None),
        OutsideKind::GitHub => (KindShown::GitHub, None),
        OutsideKind::OpenId { .. } => (KindShown::OpenId, None),
        OutsideKind::Saml(server) => {
            let ours = outside_saml_id(origin, login.id);
            let shown = BySamlShown::of(server, ours, call.saml.as_ref(), reader(&call.by));
            (KindShown::Saml, Some(shown))
        }
    };
    let (only_domain, only_with) = match (kind, login.only) {
        (KindShown::Google, Some(only)) => (Some(only.is), None),
        (_, only) => (
            None,
            only.map(|OnlyIf { claim, is }| OnlyWithShown { claim, is }),
        ),
    };
    OutsideLoginShown {
        id: login.id.as_uuid(),
        kind,
        issuer,
        title: login.title,
        return_address,
        try_address: outside_tried_at(origin, call.by.organization(), login.id),
        client_id: login.client_id,
        has_secret: login.has_secret,
        only_domain,
        only_with,
        lets_in: match login.lets_in {
            LetsIn::HereOrInvited => LetsInShown::HereOrInvited,
            LetsIn::Everybody => LetsInShown::Everybody,
        },
        saml,
        enabled: login.on,
        customers_of: login
            .customers_of
            .into_iter()
            .map(|app| Short::of(app, AppId::as_uuid))
            .collect(),
        key_still_at: None,
        who_could_come,
        tried_at: login.tried_at,
        set_up_by: None,
        tried_by: None,
        version: login.version,
        notes,
    }
}

impl BySamlShown {
    fn of(
        server: TheirSaml,
        our_id: String,
        setup: &dyn SamlSetup,
        reader: Option<MembershipId>,
    ) -> Self {
        let whose = |set: Option<WhoSet>| {
            let (by, word) = set.map(|set| (set.by, set.on_word_of)).unzip();
            let word = word.flatten();
            let word = word.map(|one| Who::of(one, MembershipId::as_uuid));
            (by.map(ActorShown::from), word)
        };
        let is_new = |at: Option<OffsetDateTime>| at.is_some_and(|at| server.is_new(at));
        let each = server.certificates.iter();
        let certificates = each.map(|one| {
            let (added_by, added_on_word_of) = whose(one.added_by.clone());
            TheirCertificateShown {
                fingerprint: shown_fingerprint(&one.fingerprint),
                ends_at: one.ends_at,
                added_at: one.added_at,
                added_by,
                added_on_word_of,
                is_new: is_new(one.added_at),
                in_last_try: server.in_last_try(one).map(|is| match is {
                    InTry::Signed => InTryShown::Signed,
                    InTry::SameKey => InTryShown::SameKey,
                    InTry::Nothing => InTryShown::Nothing,
                }),
                same_key_as: server
                    .certificates
                    .iter()
                    .filter(|other| other.key == one.key && other.fingerprint != one.fingerprint)
                    .map(|other| shown_fingerprint(&other.fingerprint))
                    .collect(),
                is_authority: setup.is_authority(&one.der),
                last_signed_at: one.last_signed_at,
                signs_people_in: one.signs_people_in,
                key_may_be_known: one.key_may_be_known,
            }
        });
        let certificates = certificates.collect();
        let sign_in_is_new = is_new(server.sign_in_set_at);
        let SamlHistory {
            sign_in_set_by,
            last_try,
            turned_on_at,
            people,
        } = *server.history;
        let (sign_in_set_by, sign_in_set_on_word_of) = whose(sign_in_set_by);
        let were = |all: Vec<Before>| all.into_iter().map(|one| one.was).collect();
        let people = people.into_iter().map(|one| SetterShown {
            id: one.id,
            name: one.name,
            address: one.at.into_iter().next(),
            left_at: one.left_at,
            names_before: were(one.before),
            addresses_before: were(one.was_at),
            is_you: reader.is_some_and(|you| you.as_uuid() == one.id),
        });
        Self {
            our_id,
            sign_in_host: server.sign_in.as_deref().map(|at| host_in(at).to_owned()),
            sign_in_address: server.sign_in,
            sign_in_set_at: server.sign_in_set_at,
            sign_in_set_by,
            sign_in_set_on_word_of,
            sign_in_is_new,
            address_attribute: server.address_in,
            name_attribute: server.name_in,
            certificates,
            last_try: last_try.map(|last| LastTryShown {
                by: last.by.map(|one| Who::of(one, MembershipId::as_uuid)),
                certificate: shown_fingerprint(&last.what.with),
                name_is_address: last.what.name_is_address,
            }),
            turned_on_at,
            people: people.collect(),
        }
    }
}

fn not_tried() -> Note {
    Note::new(
        "not_tried",
        "Nobody has tried it as it is now.",
        "An owner or an admin opens \"try_address\" in their browser, and goes there and back with an account of their own. An agent cannot.",
    )
}

/// What a login by SAML lacks, and what is to be known of its certificates.
fn to_do(
    server: &TheirSaml,
    login: &OutsideLoginSettings,
    at: &str,
    now: OffsetDateTime,
) -> Vec<Note> {
    let (found_at, mut notes) = (
        found_at(&login.kind),
        Vec::from_iter(known_here(server, login.on, at)),
    );
    let unused = server.certificates.iter();
    let unused = unused.filter(|one| login.on && one.last_signed_at.is_none());
    let unused: Vec<_> = unused
        .map(|one| shown_fingerprint(&one.fingerprint))
        .collect();
    let there = [
        (
            server.issuer.is_some(),
            "what it calls itself",
            "\"issuer\"",
        ),
        (
            server.sign_in.is_some(),
            "the address where people sign in there",
            "\"sign_in_address\" in \"saml\"",
        ),
        (
            !server.certificates.is_empty(),
            "a certificate that it signs with",
            "\"certificates\" in \"saml\"",
        ),
    ];
    let missing = there.into_iter().filter(|(is_there, ..)| !is_there);
    let (words, fields): (Vec<_>, Vec<_>) = missing.map(|(_, what, field)| (what, field)).unzip();
    if !unused.is_empty() {
        notes.push(Note::new(
            "certificate_not_used",
            format!("Nothing was signed yet by {}.", unused.join(" or ")),
            format!("Nobody can try a new certificate before the other server uses it. Compare it with what that server shows. Once \"signs_people_in\" is true of it, take the one from before away with {at}: \"taken_because\" is \"replaced\"."),
        ));
    } else if words.is_empty() && login.tried_at.is_none() {
        notes.push(not_tried());
    }
    if !words.is_empty() {
        notes.push(Note::new(
            "server_missing",
            format!("Not here yet of the other server: {}.", words.join(", ")),
            format!("{found_at} Then give {}, with {at}. \"POST /api/v1/organizations/{{organization}}/outside-logins/metadata\" reads all three from the other server's own metadata.", fields.join(", ")),
        ));
    }
    for (first, one) in server.certificates.iter().enumerate() {
        let mut others = server.certificates.iter().skip(first + 1);
        if let Some(other) = others.find(|other| other.key == one.key) {
            let [one, other] = [one, other].map(|one| shown_fingerprint(&one.fingerprint));
            notes.push(Note::new(
                "same_key",
                format!("The certificates {one} and {other} have one key, so whoever has it comes in by either."),
                "That is usual when a server makes its certificate anew. When somebody else may have the key, take one of them away with \"taken_because\" as \"key_may_be_known\": then both go.",
            ));
        }
    }
    if let Some(one) = server.ends_soon(now) {
        let (day, is) = (one.ends_at.date(), shown_fingerprint(&one.fingerprint));
        let ends = if one.ends_at > now { "ends" } else { "ended" };
        notes.push(Note::new(
            "certificate_ends",
            format!("The certificate {is} {ends} on {day}, and there is none that ends later. The other server will need a new one, and Hallkeep has to have it before that server uses it. Sign-ins go on after this day."),
            format!("Get the new one from whoever looks after that server, and give both in \"certificates\" with {at}."),
        ));
    }
    notes
}

/// That the login still goes by a key that others may have, and by which certificates.
fn known_here(server: &TheirSaml, is_on: bool, at: &str) -> Option<Note> {
    let known = server
        .certificates
        .iter()
        .filter(|one| one.key_may_be_known);
    let known: Vec<_> = known
        .map(|one| shown_fingerprint(&one.fingerprint))
        .collect();
    if known.is_empty() {
        return None;
    }
    let does = match is_on {
        true => "Whoever has it can come in as anybody who is connected.",
        false => "Nobody comes in while the login is off, so take it away before it is turned on.",
    };
    Some(Note::new(
        "known_key_here",
        format!(
            "Still there: {}. Somebody said here that others may have the key, and this login goes on believing it. {does}",
            listed(&known)
        ),
        format!(
            "Leave it out of \"certificates\" with {at}: \"taken_because\" is \"key_may_be_known\". Where no other one stays and the login is on, give the server's new one in the same request, or turn the login off first."
        ),
    ))
}

async fn list<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let logins = call.storage.outside_logins(&call.by).await;
    let logins = logins.map_err(failed)?.into_iter();
    let another = OutsideKind::OpenId {
        issuer: String::new(),
    };
    let kinds = [
        (KindShown::Google, OutsideKind::Google),
        (KindShown::GitHub, OutsideKind::GitHub),
        (KindShown::OpenId, another),
        (KindShown::Saml, OutsideKind::Saml(TheirSaml::default())),
    ];
    let told = |(shown, kind): (KindShown, OutsideKind)| KindTold {
        kind: shown,
        they_learn: they_learn(&kind),
        who_could_come: who_could_come(&kind, None),
        whoever_runs_it: WHOEVER_RUNS_IT,
        found_at: found_at(&kind),
    };
    Ok(Answer::of(&OutsideLoginsShown {
        logins: logins.map(|login| shown(&call, login)).collect(),
        kinds: kinds.into_iter().map(told).collect(),
    }))
}

/// Text that is judged by the crate for outside logins. What it is, is not repeated.
fn plain(value: &Value) -> Read<String> {
    text(value).map(str::to_owned)
}

fn lets_in(value: &Value) -> Read<LetsIn> {
    LetsIn::from_name(text(value)?).map_or_else(
        || {
            wrong(
                "There is no such way to let people in.",
                "Give here_or_invited or everybody.",
            )
        },
        Ok,
    )
}

/// Null takes it away, where there can be one already.
fn only_with(body: &mut Fields, is_new: bool) -> Option<Option<OnlyIf>> {
    const NAME: &str = "only_with";
    if !is_new && body.peek(NAME).is_some_and(Value::is_null) {
        return body.may_end(NAME, |_| wrong("This is null.", "Leave it out."));
    }
    let was_sent = body.has(NAME);
    body.part(NAME, |only| {
        if was_sent {
            only.has_to_be_there("claim", "\"department\"");
            only.has_to_be_there("is", "\"sales\"");
        }
        let claim = only.may("claim", plain);
        let is = only.may("is", plain);
        Some(Some(OnlyIf {
            claim: claim?,
            is: is?,
        }))
    })
}

/// What both a new login and a change can say.
#[derive(Default)]
struct Sent {
    title: Option<String>,
    client_id: Option<String>,
    secret: Option<String>,
    only: Option<Option<OnlyIf>>,
    lets_in: Option<LetsIn>,
    saml: TheirSamlChange,
}

/// What reads a certificate as somebody pasted it.
type ReadsCertificate<'a> = &'a dyn Fn(&str) -> Result<TheirCertificate, String>;

/// What it says of a server that speaks SAML, but for what that one calls itself. A certificate that the login has
/// already is known by its fingerprint.
fn by_saml(
    body: &mut Fields,
    had: &[TheirCertificate],
    reads: ReadsCertificate<'_>,
) -> TheirSamlChange {
    let certificate = |value: &Value| {
        let text = text(value)?;
        // In either case of its letters, as programs print one in each.
        let is_it = |one: &&TheirCertificate| {
            shown_fingerprint(&one.fingerprint).eq_ignore_ascii_case(text.trim())
        };
        if let Some(one) = had.iter().find(is_it) {
            return Ok(one.clone());
        }
        // A fingerprint of one that is not here is from a list that has changed since. It is said before the version is
        // held, so it has to say so itself: no certificate failed to read.
        let pairs = || text.trim().split(':');
        let is_pair = |two: &str| two.len() == 2 && two.bytes().all(|one| one.is_ascii_hexdigit());
        if pairs().count() == 32 && pairs().all(is_pair) {
            return wrong(
                "It was changed since you read it: this login has no certificate with that fingerprint now. Nothing was changed.",
                "Read the login again, and send what it shows then, with what is to be added.",
            );
        }
        reads(text).or_else(|why| {
            wrong(
                why,
                "Give the certificate itself, in PEM, with its first and its last line. A fingerprint is enough only for one that this login has.",
            )
        })
    };
    let fewer = "Leave out those that the server no longer uses.";
    body.part("saml", |saml| TheirSamlChange {
        issuer: None,
        sign_in: saml.may("sign_in_address", rules::link_address),
        certificates: saml.may("certificates", |value| {
            each(value, MOST_THEIR_CERTIFICATES, fewer, certificate)
        }),
        address_in: saml.may_end("address_attribute", plain),
        name_in: saml.may_end("name_attribute", plain),
        taken_because: saml.may(TAKEN_BECAUSE, |value| {
            TakenBecause::from_name(text(value)?)
                .map_or_else(|| wrong("There is no such reason.", WHICH_REASON), Ok)
        }),
    })
}

const TAKEN_BECAUSE: &str = "taken_because";
const WHICH_REASON: &str = "Give \"replaced\" when the server uses another one now: nobody is signed out. Give \"key_may_be_known\" when somebody else may have the key: each certificate with that key goes and no login takes one with it anew, and whoever came in by the login signs in again. Apps are told nothing: somebody who is in one stays there until it asks again.";

/// Says of each field that only another kind of login has it.
fn not_of_this_kind(body: &mut Fields, kind: &OutsideKind) {
    let (fields, detail): (&[&str], _) = if kind.saml().is_some() {
        let detail = "A server that speaks SAML gives out no client ID and no secret.";
        (&["client_id", "client_secret"], detail)
    } else {
        (&["saml"], "Only a server that speaks SAML has this.")
    };
    for field in fields {
        if body.has(field) {
            body.fault(field, detail, "Leave it out.");
        }
    }
}

/// Reads all of it, whatever the kind is, so that whoever sent something for another kind learns that and not that
/// there is no such field. Null takes a condition away, where there can be one already.
fn read(
    body: &mut Fields,
    kind: Option<&OutsideKind>,
    is_new: bool,
    reads: ReadsCertificate<'_>,
) -> Sent {
    if let Some(kind) = kind {
        not_of_this_kind(body, kind);
    }
    let had = kind.and_then(OutsideKind::saml);
    let had = had.map_or(&[][..], |server| &server.certificates);
    let saml = by_saml(body, had, reads);
    let of_company = |is: String| OnlyIf {
        claim: GOOGLE_COMPANY.to_owned(),
        is,
    };
    let title = body.may("title", rules::title);
    let client_id = body.may("client_id", plain);
    let secret = body.may("client_secret", plain);
    let (has_domain, has_with) = (body.has("only_domain"), body.has("only_with"));
    let domain = if is_new {
        body.may("only_domain", rules::company_domain).map(Some)
    } else {
        body.may_end("only_domain", rules::company_domain)
    };
    let with = only_with(body, is_new);
    let is_google = matches!(kind, Some(OutsideKind::Google));
    if has_domain && kind.is_some() && !is_google {
        let fix = "Leave it out. Another server that speaks OpenID Connect is narrowed with \"only_with\", and no other can be.";
        body.fault(
            "only_domain",
            "Only Google says of which company an account is.",
            fix,
        );
    }
    let takes_claims = matches!(kind, None | Some(OutsideKind::OpenId { .. }));
    if has_with && !takes_claims {
        let fix = "Leave it out. Google is narrowed with \"only_domain\", and no other can be.";
        body.fault(
            "only_with",
            "This server signs nothing that could be asked for.",
            fix,
        );
    }
    Sent {
        title,
        client_id,
        secret,
        only: if is_google {
            domain.map(|is| is.map(of_company))
        } else {
            with
        },
        lets_in: body.may("lets_in", lets_in),
        saml,
    }
}

/// Holds it against the rules of whoever will use it, a field at a time, so that each fault has its place. Nothing is
/// asked of the other server here.
fn judge(kind: &OutsideKind, sent: &Sent, returns_to: &str) -> Vec<Fault> {
    let Ok(returns_to) = Url::parse(returns_to) else {
        return Vec::new();
    };
    // What stands in where nothing was sent.
    const FITS: &str = "a";
    let whole = |only: Option<&OnlyIf>, id: &str, secret: &str| {
        let kind = Kind::of(kind, only)?;
        Login::new(kind, id, Secret::new(secret), returns_to.clone()).err()
    };
    let only = sent.only.as_ref().and_then(Option::as_ref);
    let of_only = match kind {
        OutsideKind::Google => "only_domain",
        _ => "only_with",
    };
    let id = sent.client_id.as_deref().unwrap_or(FITS);
    let secret = sent.secret.as_deref().unwrap_or(FITS);
    // Without a server there is nothing else to judge.
    if let Some(why) = whole(None, FITS, FITS) {
        return vec![unfit("issuer", why)];
    }
    // Whoever reads who could come would read it the other way around.
    let narrowed = if only.is_some_and(|only| turns_writing(&only.is)) {
        let turned = "What the claim has to say has a mark in it that turns the direction of writing. Type it by hand, without what came along when it was copied.";
        Some(in_two(of_only, turned))
    } else {
        whole(only, FITS, FITS).map(|why| unfit(of_only, why))
    };
    let of_client = [
        ("client_id", whole(None, id, FITS)),
        ("client_secret", whole(None, FITS, secret)),
    ];
    let of_client = of_client.into_iter();
    let of_client = of_client.filter_map(|(field, why)| Some(unfit(field, why?)));
    narrowed.into_iter().chain(of_client).collect()
}

/// What a configuration file says of a login and nobody could use, each where the file has it. The file alone says
/// whether that is so: what is there already is only known to the store.
pub(crate) fn unfit_in_a_file(
    login: &WantedOutsideLogin,
    origin: &str,
    setup: &dyn SamlSetup,
) -> Vec<(Spot, Fault)> {
    // What stands in for the server of one that is there already.
    const THERE: &str = "https://login.example.com";
    let change = login.change();
    let issuer = login.issuer.as_ref().map(|issuer| issuer.is.as_str());
    let Some(kind) = login.kind.is.of(Some(issuer.unwrap_or(THERE))) else {
        return Vec::new();
    };
    let returns_to = outside_returns_to(origin, OutsideLoginId::new());
    let faults = if kind.saml().is_some() {
        judge_saml(&change.saml, setup)
    } else {
        let sent = Sent {
            client_id: change.client_id,
            only: change.only,
            ..Sent::default()
        };
        judge(&kind, &sent, &returns_to)
    };
    let at = login.called.place();
    let placed = faults.into_iter().map(|fault| {
        let (spot, field) = (login.spot_at(&fault.field), &fault.field);
        let at = format!("{at}.{field}");
        (spot, Fault { field: at, ..fault })
    });
    placed.collect()
}

fn unfit(field: &str, why: Unfit) -> Fault {
    in_two(field, &why.to_string())
}

/// The same for a server that speaks SAML.
fn judge_saml(sent: &TheirSamlChange, setup: &dyn SamlSetup) -> Vec<Fault> {
    let unfit = setup.unfit_of_theirs(sent).into_iter();
    unfit
        .map(|one| match one.field {
            "issuer" => in_two(one.field, &one.detail),
            field => in_two(&format!("saml.{field}"), &one.detail),
        })
        .collect()
}

/// The crates' own words are for whoever set it up already: what is wrong, and then what to do.
fn in_two(field: &str, said: &str) -> Fault {
    let (detail, fix) = said.split_once(". ").unwrap_or((said, "Give another."));
    let detail = format!("{}.", detail.trim_end_matches('.'));
    Fault::new(field, Code::ValueWrong, detail, fix)
}

fn sealed<S>(
    call: &Call<S>,
    login: OutsideLoginId,
    sent: Sent,
) -> Result<OutsideLoginChange, Problem> {
    let place = outside_secret_place(call.by.organization(), login);
    let seal = |secret: String| {
        let sealed = call.ring.seal(&place, secret.as_bytes());
        let sealed = sealed.map_err(Problem::failed)?;
        Ok::<_, Problem>(SealedOutsideSecret(sealed.as_bytes().to_vec()))
    };
    Ok(OutsideLoginChange {
        title: sent.title,
        client_id: sent.client_id,
        secret: sent.secret.map(seal).transpose()?,
        only: sent.only,
        lets_in: sent.lets_in,
        saml: sent.saml,
    })
}

fn refused(faults: Vec<Fault>) -> Result<(), Problem> {
    let count = faults.len();
    if count == 0 {
        Ok(())
    } else {
        Err(Problem::first_faults(faults, count))
    }
}

async fn add<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let kind = body.need("kind", "\"google\"", |value| match text(value)? {
        "google" => Ok(KindShown::Google),
        "github" => Ok(KindShown::GitHub),
        "open_id" => Ok(KindShown::OpenId),
        "saml" => Ok(KindShown::Saml),
        _ => wrong(
            "There is no such kind of outside login.",
            "Give google, github, open_id for any other that speaks OpenID Connect, or saml.",
        ),
    });
    if matches!(kind, Some(KindShown::Saml)) {
        body.has_to_be_there("title", "\"Northwind\"");
    }
    if matches!(kind, Some(KindShown::OpenId)) {
        body.has_to_be_there("issuer", "\"https://login.example.com\"");
    }
    let issuer = body.may("issuer", plain);
    if issuer.is_some() && matches!(kind, Some(KindShown::Google | KindShown::GitHub)) {
        body.fault(
            "issuer",
            "Google and GitHub are known by their names.",
            "Leave it out, or give open_id as the kind for another server.",
        );
    }
    let mut calls_itself = None;
    let kind = match (kind, issuer) {
        (Some(KindShown::Saml), issuer) => {
            calls_itself = issuer;
            Some(OutsideKind::Saml(TheirSaml::default()))
        }
        (Some(KindShown::Google), _) => Some(OutsideKind::Google),
        (Some(KindShown::GitHub), _) => Some(OutsideKind::GitHub),
        (Some(KindShown::OpenId), Some(issuer)) => Some(OutsideKind::OpenId { issuer }),
        _ => None,
    };
    let mut sent = read(&mut body, kind.as_ref(), true, &|text| {
        call.saml.their_certificate(text)
    });
    sent.saml.issuer = calls_itself;
    let (sent, kind) = body.done(kind.map(|kind| (sent, kind)))?;
    let id = OutsideLoginId::new();
    let returns_to = outside_returns_to(&call.issuer, id);
    refused(judge(&kind, &sent, &returns_to))?;
    refused(judge_saml(&sent.saml, &*call.saml))?;
    let new = NewOutsideLogin {
        id,
        set: sealed(&call, id, sent)?,
        kind,
    };
    let once = call.once.take();
    let made = call
        .storage
        .add_outside_login(&call.by, &new, once.as_ref(), call.now);
    let made = made.await.map_err(failed)?;
    let before = matches!(made, Made::Before(_));
    let login = made.into_inner();
    let version = login.version;
    Ok(Answer::made(&shown(&call, login), before).at_version(version))
}

fn wanted<S>(call: &Call<S>) -> Result<OutsideLoginId, Problem> {
    let id = uuid(call.name("outside_login")).map(OutsideLoginId::from_uuid);
    id.ok_or_else(|| OutsideLoginFailure::NotThere.into())
}

async fn there<S: Storage>(call: &Call<S>) -> Result<OutsideLoginSettings, Problem> {
    let wanted = wanted(call)?;
    let logins = call.storage.outside_logins(&call.by).await;
    let mut logins = logins.map_err(failed)?.into_iter();
    let login = logins.find(|login| login.id == wanted);
    login.ok_or_else(|| OutsideLoginFailure::NotThere.into())
}

async fn one<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let login = there(&call).await?;
    let version = login.version;
    let (id, tried) = (login.id, login.tried_at.is_some());
    let mut shown = shown(&call, login);
    // Whoever turns it on takes the word of its server, and of whoever set it up.
    if call.by.may(Permission::ReadAuditLog) {
        let who = call.storage.who_set_up_outside_login(&call.by, id).await;
        let (set_up_by, tried_by) = who.map_err(failed)?;
        shown.set_up_by = set_up_by.map(Into::into);
        shown.tried_by = tried_by.filter(|_| tried).map(Into::into);
    }
    Ok(Answer::of(&shown).at_version(version))
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    // Which kind it is never changes, nor what the server calls itself once that was said, so it is the same when the
    // change is made.
    let was = there(&call).await?;
    let (id, kind) = (was.id, was.kind);
    let mut body = std::mem::take(&mut call.body);
    if body.has("issuer") && kind.saml().is_none() {
        body.fault(
            "issuer",
            "Which server a login leads to never changes.",
            "Leave it out. For another server, add another login.",
        );
    }
    let calls_itself = body.may("issuer", plain);
    let mut sent = read(&mut body, Some(&kind), false, &|text| {
        call.saml.their_certificate(text)
    });
    sent.saml.issuer = calls_itself;
    let sent = body.done(Some(sent))?;
    let returns_to = outside_returns_to(&call.issuer, id);
    refused(judge(&kind, &sent, &returns_to))?;
    refused(judge_saml(&sent.saml, &*call.saml))?;
    let because = sent.saml.taken_because;
    let change = sealed(&call, id, sent)?;
    let done = call
        .storage
        .change_outside_login(&call.by, id, call.version, &change);
    let login = done.await.map_err(failed)?;
    let version = login.version;
    let after = because.zip(kind.saml().zip(login.kind.saml()));
    let is_known = matches!(after, Some((TakenBecause::KeyMayBeKnown, _)));
    let others = match &after {
        Some((_, (was, is))) if is_known => {
            let gone: Vec<_> = gone_from(was, is).iter().map(|one| one.key).collect();
            let logins = read_logins(&call.storage, &call.by).await;
            logins.map(|logins| with_such(&logins, |one| gone.contains(&one.key)))
        }
        _ => None,
    };
    let after = after.map(|(because, (was, is))| after_one_went(because, was, is, login.on));
    let mut shown = shown(&call, login);
    if is_known {
        shown.notes.extend(at_others(others.as_deref(), "that key"));
        shown.key_still_at = others;
    }
    shown.notes.extend(after.unwrap_or_default());
    Ok(Answer::of(&shown).at_version(version))
}

fn gone_from<'a>(was: &'a TheirSaml, is: &TheirSaml) -> Vec<&'a TheirCertificate> {
    let is_there = |one: &TheirCertificate| {
        let mut all = is.certificates.iter();
        all.any(|other| other.fingerprint == one.fingerprint)
    };
    let all = was.certificates.iter();
    all.filter(|one| !is_there(one)).collect()
}

/// None when they cannot be read, which keeps nobody from what is done already.
async fn read_logins<S: Storage>(storage: &S, by: &Acting) -> Option<Vec<OutsideLoginSettings>> {
    let logins = storage.outside_logins(by).await;
    let warn = |error: &_| {
        tracing::warn!(code = "outside_logins_not_read", error = %error, "Which logins have a certificate with a key that may be known could not be read.");
    };
    logins.inspect_err(warn).ok()
}

/// The logins that have such a certificate, with which those are.
fn with_such(
    logins: &[OutsideLoginSettings],
    is_such: impl Fn(&TheirCertificate) -> bool,
) -> Vec<KeyStillAt> {
    let those = logins.iter().map(|one| {
        let all = one
            .kind
            .saml()
            .into_iter()
            .flat_map(|server| &server.certificates);
        let such = all.filter(|one| is_such(one));
        KeyStillAt {
            id: one.id.as_uuid(),
            title: one.title.clone(),
            enabled: one.on,
            certificates: such
                .map(|one| shown_fingerprint(&one.fingerprint))
                .collect(),
        }
    });
    those.filter(|one| !one.certificates.is_empty()).collect()
}

/// The same for whoever reads later that a person allowed it: the logins that have a key now of which somebody said
/// that others may have it. An approval and the logins are both for whoever has [`Permission::Read`], so no title goes to
/// anybody who could not read it there.
pub(crate) async fn still_known<S: Storage>(
    storage: &S,
    by: &Acting,
) -> (Option<Vec<KeyStillAt>>, Option<Note>) {
    let logins = read_logins(storage, by).await;
    let others = logins.map(|logins| with_such(&logins, |one| one.key_may_be_known));
    let note = at_others(others.as_deref(), "a key that others may have");
    (others, note)
}

/// Where a key that others may have still counts, or will once somebody turns the login on.
fn at_others(others: Option<&[KeyStillAt]>, key: &str) -> Option<Note> {
    let Some(others) = others else {
        return Some(Note::new(
            "key_at_others",
            format!("Whether another login here has a certificate with {key} could not be read."),
            "Look at each of them, and take it away there too, with \"key_may_be_known\".",
        ));
    };
    let named = |is_on: bool| {
        let those = others.iter().filter(|one| one.enabled == is_on);
        let those: Vec<_> = those
            .map(|one| format!("{} ({})", quoted(&one.title), listed(&one.certificates)))
            .collect();
        (!those.is_empty()).then(|| listed(&those))
    };
    let on = named(true).map(|those| format!("A certificate with {key} is still at {those}, so whoever has the key can come in there. Take it away there too."));
    let off = named(false).map(|those| format!("A certificate with {key} is still at {those}, where nobody comes in while it is off. Take it away there before it is turned on."));
    let said: Vec<_> = on.into_iter().chain(off).collect();
    (!said.is_empty()).then(|| {
        Note::new(
            "key_at_others",
            said.join(" "),
            "\"key_still_at\" has their ids. Leave that certificate out of \"certificates\" there, with \"taken_because\" as \"key_may_be_known\".",
        )
    })
}

/// What is left to do once a certificate is gone.
fn after_one_went(
    because: TakenBecause,
    was: &TheirSaml,
    is: &TheirSaml,
    is_on: bool,
) -> Vec<Note> {
    if because == TakenBecause::KeyMayBeKnown {
        let signs_in = if is_on {
            "Whoever came in by the login has to sign in again."
        } else {
            "Nobody comes in by the login while it is off."
        };
        return vec![Note::new(
            "key_was_known",
            format!(
                "Each certificate of this login with that key is gone, and no login here takes one with it anew. {signs_in} The agents that it let in go on. Apps are told nothing: somebody who is in one stays there until it asks again."
            ),
            "Look at whom it let in: \"GET /api/v1/organizations/{organization}/outside-logins/{outside_login}/let-in\". Whoever had the key may have come in as any of them, so end their sessions in the apps themselves.",
        )];
    }
    let twins = gone_from(was, is).into_iter().flat_map(|gone| {
        let stay = is.certificates.iter();
        let twins = stay.filter(|one| one.key == gone.key);
        twins.map(move |one| [gone, one].map(|one| shown_fingerprint(&one.fingerprint)))
    });
    let twins = twins.map(|[gone, one]| {
        Note::new(
            "key_still_there",
            format!("The certificate {gone} is gone, and {one} has the same key, so whoever has that key comes in by it as before."),
            "That is usual when a server makes its certificate anew. When somebody else may have the key, take that one away too, with \"key_may_be_known\".",
        )
    });
    twins.collect()
}

async fn metadata<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    const FIX: &str = "Open it yourself to see what is there. What the server calls itself, its address and its certificate can be typed too. An address that is wrong in there is set right by whoever looks after that server.";
    let (field, metadata) = sent_metadata(&mut call, FIX).await?;
    let is_wrong = |why: String| Fault::new(field, Code::ValueWrong, why, FIX);
    let said = call.saml.read_theirs(&metadata).map_err(is_wrong)?;
    let (Some(issuer), Some(sign_in_address)) = (said.issuer, said.sign_in) else {
        return Err(Problem::failed("metadata was read without what it says"));
    };
    // What could not be saved is told now.
    if let Err(why) = hallkeep_config::values::link_address(&sign_in_address) {
        let why = format!(
            "Its address where people sign in cannot be used. {}",
            why.detail
        );
        return Err(is_wrong(why).into());
    }
    let keys = said.certificates.iter().map(|one| one.key).collect();
    let known = call.storage.known_keys(&call.by, keys).await;
    let known = known.map_err(failed)?;
    let each = said.certificates.iter().map(|one| {
        Ok(InMetadataShown {
            certificate: call.saml.certificate_text(&one.der)?.into(),
            key_may_be_known: known.contains(&one.key),
        })
    });
    let certificates: Result<Vec<_>, String> = each.collect();
    Ok(Answer::of(&TheirMetadataShown {
        issuer,
        sign_in_host: host_in(&sign_in_address).to_owned(),
        sign_in_address,
        certificates: certificates.map_err(Problem::failed)?,
    }))
}

async fn remove<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let was = there(&call).await?;
    let removed = call
        .storage
        .remove_outside_login(&call.by, was.id, call.version);
    removed.await.map_err(failed)?;
    let was = OutsideLoginShown {
        notes: Vec::new(),
        ..shown(&call, was)
    };
    Ok(Answer::of(&was))
}

/// The person who asks, by their place in the organization.
fn reader(by: &Acting) -> Option<MembershipId> {
    match by.actor() {
        Actor::Person(member) => Some(member),
        _ => None,
    }
}

fn authorities(server: &TheirSaml, setup: &dyn SamlSetup) -> Vec<[u8; 32]> {
    let all = server.certificates.iter();
    let all = all.filter(|one| setup.is_authority(&one.der));
    all.map(|one| one.fingerprint).collect()
}

/// A refusal with what the login believes as it is now, since whoever turns it on answers for that.
async fn with_what_it_believes<S: Storage>(call: &Call<S>, mut why: Problem) -> Problem {
    let told = [
        Code::VersionOld,
        Code::OutsideLoginCertificateDoubted,
        Code::OutsideLoginNamesAreAddresses,
    ];
    if told.contains(&why.code)
        && let Ok(login) = there(call).await
        && let Some(server) = login.kind.saml()
        && let Some(believed) = server.believes(&authorities(server, call.saml.as_ref()))
    {
        let reader = reader(&call.by);
        let mut says = words::who_is_believed(&believed, reader, &server.history.people);
        // A name alone is whatever somebody calls themselves.
        for one in &server.history.people {
            let is_reader = reader.is_some_and(|you| you.as_uuid() == one.id);
            if let Some(at) = one.at.first().filter(|_| !is_reader) {
                let has = if one.left_at.is_some() { "had" } else { "has" };
                says.push(format!(
                    "{} {has} the address {}.",
                    quoted(&one.name),
                    quoted(at)
                ));
            }
        }
        why.detail = format!("{} {}", why.detail, says.join(" "));
    }
    why
}

async fn turn_on<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let version = call.version.ok_or_else(no_version)?;
    let mut body = std::mem::take(&mut call.body);
    let is = there(&call).await?;
    let server = is.kind.saml();
    let has = server.map_or(&[][..], |server| &server.certificates);
    let kept = body.may("kept_certificates", |value| {
        let fewer = "Name only those that the login has.";
        each(value, MOST_THEIR_CERTIFICATES, fewer, |one| {
            let named = text(one)?.trim();
            let mut all = has.iter();
            let one =
                all.find(|one| shown_fingerprint(&one.fingerprint).eq_ignore_ascii_case(named));
            one.map_or_else(
                || {
                    wrong(
                        "The login has no certificate with this fingerprint.",
                        "Read the login again, and give the \"fingerprint\" of each as it is there.",
                    )
                },
                |one| Ok(one.fingerprint),
            )
        })
    });
    let names_are_addresses = body.may("names_are_addresses", flag);
    let (kept, names_are_addresses) = body.done(Some((kept, names_are_addresses)))?;
    let read = TurnOnOutside {
        version,
        kept: kept.unwrap_or_default(),
        names_are_addresses: names_are_addresses.unwrap_or_default(),
        authorities: server.map_or_else(Vec::new, |server| authorities(server, call.saml.as_ref())),
    };
    let on = call.storage.turn_on_outside_login(&call.by, is.id, &read);
    let login = match on.await {
        Ok(login) => login,
        Err(why) => return Err(with_what_it_believes(&call, failed(why)).await),
    };
    let version = login.version;
    Ok(Answer::of(&shown(&call, login)).at_version(version))
}

async fn turn_off<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let login = wanted(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let end = body.may("end_agents", |value| {
        let fewer = "Turn it off with no more than 100, and end the others by themselves.";
        each(value, usize::from(MOST_SHOWN), fewer, |agent| {
            let id = uuid(text(agent)?).map(AgentId::from_uuid);
            id.map_or_else(
                || {
                    wrong(
                        "This is not the id of an agent.",
                        "Give the \"id\" of each, as the list of whom the login let in has it.",
                    )
                },
                Ok,
            )
        })
    });
    let end = body.done(Some(end))?.unwrap_or_default();
    let off = call
        .storage
        .turn_off_outside_login(&call.by, login, &end, call.now);
    let login = off.await.map_err(failed)?;
    Ok(Answer::of(&shown(&call, login)))
}

async fn open_to_customers<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    opens(call, ToCustomers::Open(KnownServer::TRIED)).await
}

async fn close_to_customers<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    opens(call, ToCustomers::Closed).await
}

async fn opens<S: Storage>(call: Call<S>, to: ToCustomers<'_>) -> Result<Answer, Problem> {
    let app = call.reference("app", AppId::from_uuid, Thing::App)?;
    let done = call
        .storage
        .open_to_customers(&call.by, wanted(&call)?, &app, to);
    let login = done.await.map_err(failed)?;
    Ok(Answer::of(&shown(&call, login)))
}

async fn let_in<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let came = call
        .storage
        .who_came_by(&call.by, wanted(&call)?, call.now)
        .await
        .map_err(failed)?;
    let OutsideLetIn {
        people,
        joined_lately,
        address_not_said,
        sets_up,
        no_way,
        agents,
    } = came.counts;
    let connected = came.people.into_iter();
    let connected = connected.map(|(member, connected_at)| ConnectedShown {
        member: member.id.as_uuid(),
        name: member.name,
        connected_at,
    });
    let each = came.agents.into_iter();
    Ok(Answer::of(&LetInShown {
        people: PeopleLetIn {
            connected: people,
            joined_lately,
            address_not_said,
            sets_up,
            no_way,
        },
        connected: connected.collect(),
        agents_in_all: agents,
        agents: each.map(|agent| AgentShown::of(agent, call.now)).collect(),
    }))
}

impl From<OutsideLoginFailure> for Problem {
    fn from(why: OutsideLoginFailure) -> Self {
        match why {
            OutsideLoginFailure::NotThere => Self::new(
                Code::OutsideLoginNotFound,
                "The organization has no such outside login, or has it no more.",
                "\"GET /api/v1/organizations/{organization}/outside-logins\" lists those there are.",
            ),
            OutsideLoginFailure::TooMany => Self::new(
                Code::TooManyOutsideLogins,
                format!("The organization has {MOST_OUTSIDE_LOGINS} outside logins, which is the most there can be. Nothing was added."),
                "Remove one that nobody needs with \"DELETE /api/v1/organizations/{organization}/outside-logins/{outside_login}\".",
            ),
            OutsideLoginFailure::IsOn => Self::new(
                Code::OutsideLoginIsOn,
                "People sign in by it, so whom it lets in stays as it is. Nothing was changed.",
                "Turn it off first with \"POST /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-off\". Everybody who is signed in by it alone is out then.",
            ),
            OutsideLoginFailure::NotForCustomers => Self::new(
                Code::OutsideLoginNotForCustomers,
                "Only Google and GitHub are opened to the customers of an app. Whoever runs a server whose address somebody typed could come in there as anybody. Nothing was changed.",
                "Add a login of the kind google or github for them, and open that one. A customer with a login server of its own sets that up itself.",
            ),
            OutsideLoginFailure::KindNotTried => Self::new(
                Code::OutsideLoginKindNotTried,
                "This version of Hallkeep opens no login of this kind to customers yet. Whoever makes the app could have another site with the same client ID, and come in as one of the customers' people with what they brought there. Whether the server stops that was not tried. Nothing was changed.",
                "Until then each customer adds a login of its own there with \"POST /api/v1/organizations/{organization}/outside-logins\".",
            ),
            OutsideLoginFailure::IsOff => Self::new(
                Code::OutsideLoginIsOff,
                "Nobody comes in by it while it is off, so it is opened to nobody. Nothing was changed.",
                "Turn it on first with \"POST /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-on\".",
            ),
            OutsideLoginFailure::IsOpen => Self::new(
                Code::OutsideLoginIsOpen,
                "It is open to the customers of an app. Every account that their people connected goes with it for good, and whether there are any is not known here. Nothing was removed.",
                "Leave it off to keep them. To remove it all the same, close it first with \"DELETE /api/v1/organizations/{organization}/outside-logins/{outside_login}/customers-of/{app}\", for each app.",
            ),
            OutsideLoginFailure::ByOwner => Self::new(
                Code::OutsideLoginByOwner,
                "Whoever runs the other server can come in as anybody who is connected, an owner too. So only an owner turns an outside login on, or gives one that is on another secret. With SAML it is the same for another certificate and another address where people sign in, from the moment on at which the login is on or somebody is connected to it. Nothing was changed.",
                "Ask an owner to do it, signed in. Or have an agent ask for it: then an owner is shown what it does, and says yes or no.",
            ),
            OutsideLoginFailure::NotTried => Self::new(
                Code::OutsideLoginNotTried,
                "Nobody has gone there and come back with it as it is now, so nobody knows that it works. It stays off.",
                "An owner or an admin opens its \"try_address\" in their browser, and goes there and back with an account of their own. An agent cannot. Then turn it on.",
            ),
            OutsideLoginFailure::TriedByAnother => Self::new(
                Code::OutsideLoginTriedByAnother,
                "Somebody else made the last try. Whoever could put a certificate of their own there can also try it with that one, so only a try of your own shows which is that server's. When an agent asks, it has to be a try of an owner. It stays off.",
                "Open its \"try_address\" in your browser, and go there and back with an account of your own. Then turn it on, before anybody else tries it.",
            ),
            OutsideLoginFailure::NotKept => Self::new(
                Code::OutsideLoginCertificateDoubted,
                "It has a certificate that did not sign the last try, and nobody said that it is to stay. It stays off.",
                "Take out each that you do not know, with \"PATCH /api/v1/organizations/{organization}/outside-logins/{outside_login}\", and try it again. Name those that are to stay in \"kept_certificates\".",
            ),
            OutsideLoginFailure::NamesAreAddresses => Self::new(
                Code::OutsideLoginNamesAreAddresses,
                "Its server tells people apart by their email address, and an address can go to somebody else one day, who then comes in as the person before them. It stays off.",
                "Have that server send an id that never changes, and try it again. If it cannot, somebody has to make sure that an address never goes to somebody else, or take them out here first. Only if that is so, send \"names_are_addresses\": true.",
            ),
            OutsideLoginFailure::SecondStep => Self::new(
                Code::OutsideLoginSecondStep,
                "The sign-in rules ask for a second step, and nobody is asked for one who comes by an outside login. It stays off.",
                format!("{WITHOUT_A_SECOND_STEP} Then turn it on."),
            ),
            OutsideLoginFailure::NoSuchAccount => Self::new(
                Code::OutsideAccountNotFound,
                "The person has no such account, or has it no more. Nothing was changed.",
                "\"GET /api/v1/organizations/{organization}/people/{person}/outside-accounts\" lists those there are.",
            ),
            OutsideLoginFailure::OwnAccount => Self::new(
                Code::OutsideAccountIsYours,
                "This account is your own. Nothing was changed.",
                "Take it off on your own page at /ways-in, signed in.",
            ),
            OutsideLoginFailure::TakenWhy => Fault::new(
                "saml.taken_because",
                Code::FieldMissing,
                "A certificate that is there is not in the list, and people come in by this login or are connected to it. Why it goes decides who is signed out.",
                format!("{WHICH_REASON} When it is to stay, put its fingerprint into the list."),
            )
            .into(),
            OutsideLoginFailure::NoneTaken => Fault::new(
                "saml.taken_because",
                Code::ValueWrong,
                "It takes no certificate away.",
                "Leave the one that is to go out of \"certificates\", and name the others there by their fingerprints. Or leave this out.",
            )
            .into(),
            OutsideLoginFailure::KeyComesBack(back) => Fault::new(
                "saml.certificates",
                Code::ValueWrong,
                format!("The new certificate {} has a key that somebody else may have. Somebody said so here when a certificate with it was taken away.", shown_fingerprint(&back)),
                "Have the other server make another key, and give the certificate of that one. Its metadata can name the old one for a while: \"POST /api/v1/organizations/{organization}/outside-logins/metadata\" marks that one with \"key_may_be_known\", so send the others without it.",
            )
            .into(),
            OutsideLoginFailure::LastCertificate => Fault::new(
                "saml.certificates",
                Code::ValueWrong,
                "People sign in by this login, and without a certificate it takes no answers. When the key of the last one may be known, turning it off is quicker.",
                "Turn it off with \"POST /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-off\". Or give the new certificate in the same request.",
            )
            .into(),
            OutsideLoginFailure::AnotherServer => Fault::new(
                "issuer",
                Code::ValueWrong,
                "What this server calls itself was set already, and is set once: whoever connects an account is known by it.",
                "Leave it out. For another server, or when it was wrong, add another login.",
            )
            .into(),
            OutsideLoginFailure::SameServer => Fault::new(
                "issuer",
                Code::ValueWrong,
                "Another outside login of this organization leads to this server already.",
                "Use that one. \"GET /api/v1/organizations/{organization}/outside-logins\" lists it.",
            )
            .into(),
            OutsideLoginFailure::OfAnotherKind => Fault::new(
                "kind",
                Code::ValueWrong,
                "Only another kind of outside login has some of this.",
                "Give a client ID and a secret for OpenID Connect and GitHub, and \"saml\" for a server that speaks SAML.",
            )
            .into(),
            OutsideLoginFailure::NoOwnerLeft => Self::new(
                Code::NoOwnerLeft,
                "No owner who counts here has what the sign-in rules want without it. A password alone is not enough where they want a second step. One who joined or came back within the last seven days, or has not said yet that their address is theirs, does not count, unless they send this themselves, signed in. Nothing was done.",
                "An owner who signs in by something of their own adds what is missing, a passkey or a second step beside their password, on their own page at /ways-in, and then does this themselves, signed in. One who comes by an outside login alone can add nothing there: whoever runs Hallkeep makes them a link with \"hallkeep recover-owner\", and they do this once they have a way in of their own. A certificate can also go once somebody has come in by one that stays, or an owner has tried the login with it. When their server just uses another one now, that has to be after the one that goes last signed.",
            ),
            OutsideLoginFailure::VersionWanted => crate::route::no_version(),
            OutsideLoginFailure::NotByFile => Self::new(
                Code::OutsideLoginByOwner,
                "People sign in by this outside login, or are connected to it. Whoever has the key to one of its certificates can come in as any of them, so no file says which certificates it has, nor where people sign in there. Nothing was done.",
                "Take \"certificates\" and \"sign_in_address\" out of the file, or write there what the login has now. An owner changes them by themselves, on the login's page in the console, under Settings.",
            ),
            OutsideLoginFailure::NameOfAnother => Fault::new(
                "title",
                Code::ValueWrong,
                "It reads as Google or GitHub, and leads somewhere else. Nobody else's login is called so.",
                "Give the name that your people know this server by. For Google or GitHub itself, add a login of that kind.",
            )
            .into(),
            OutsideLoginFailure::OpenToTheWorld => Fault::new(
                "lets_in",
                Code::ValueWrong,
                "Everybody can have an account there, so everybody who comes by it would be everybody there is.",
                "For Google, name your company's domain in \"only_domain\". For GitHub, give here_or_invited.",
            )
            .into(),
            OutsideLoginFailure::CannotNarrow => Fault::new(
                "only_with",
                Code::ValueWrong,
                "This server signs nothing that could be asked for.",
                "For Google, name your company's domain in \"only_domain\". GitHub and a server that speaks SAML cannot be narrowed.",
            )
            .into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use super::*;

    const BACK: &str = "https://login.example.com/outside/back/a";

    fn faults(kind: OutsideKind, sent: Value) -> Vec<String> {
        let mut body = Fields::of(sent.as_object().unwrap().clone());
        let sent = read(&mut body, Some(&kind), true, &|_| {
            Err("No. Not one.".to_owned())
        });
        let faults = match body.done(Some(sent)) {
            Ok(sent) => judge(&kind, &sent, BACK),
            Err(problem) => problem.faults,
        };
        assert!(!format!("{faults:?}").contains("hunter2"), "{faults:?}");
        faults.into_iter().map(|fault| fault.field).collect()
    }

    fn at(issuer: &str) -> OutsideKind {
        OutsideKind::OpenId {
            issuer: issuer.to_owned(),
        }
    }

    /// Refusal R60: what would believe too many is refused before it is kept, and no secret is said again.
    #[test]
    fn each_fault_of_a_login_is_told_at_its_field() {
        let good = "https://login.northwind.example";
        let nothing: [&str; 0] = [];
        assert_eq!(faults(at(good), json!({})), nothing);
        for bad in [
            "",
            "login.northwind.example",
            "http://login.northwind.example",
            "https://login.microsoftonline.com/common/v2.0",
            "https://accounts.google.com",
        ] {
            assert_eq!(
                faults(at(bad), json!({ "client_id": "" })),
                ["issuer"],
                "{bad}"
            );
        }
        for mark in ['\u{202e}', '\u{2066}'] {
            let is = format!("sales{mark}");
            let sent = json!({ "only_with": { "claim": "department", "is": is } });
            assert_eq!(faults(at(good), sent), ["only_with"]);
        }
        let sent = json!({
            "client_id": "a b",
            "client_secret": "hunter2\n",
            "only_with": { "claim": "email", "is": "robin@northwind.example" },
        });
        let expected = ["only_with", "client_id", "client_secret"];
        assert_eq!(faults(at(good), sent), expected);
        for (kind, sent, field) in [
            (
                OutsideKind::Google,
                json!({ "only_domain": "robin@northwind.example" }),
                "only_domain",
            ),
            (
                OutsideKind::Google,
                json!({ "only_domain": null }),
                "only_domain",
            ),
            (
                OutsideKind::Google,
                json!({ "only_with": { "claim": "a", "is": "b" } }),
                "only_with",
            ),
            (
                OutsideKind::GitHub,
                json!({ "only_domain": "northwind.example" }),
                "only_domain",
            ),
            (
                at(good),
                json!({ "only_domain": "northwind.example" }),
                "only_domain",
            ),
            (
                OutsideKind::Google,
                json!({ "lets_in": "nobody" }),
                "lets_in",
            ),
            (OutsideKind::Google, json!({ "enabled": true }), "enabled"),
            (at(good), json!({ "saml": {} }), "saml"),
            (saml(), json!({ "client_id": "hallkeep" }), "client_id"),
            (
                saml(),
                json!({ "client_secret": "hunter2" }),
                "client_secret",
            ),
            (
                saml(),
                json!({ "only_domain": "northwind.example" }),
                "only_domain",
            ),
            (
                saml(),
                json!({ "only_with": { "claim": "a", "is": "b" } }),
                "only_with",
            ),
        ] {
            assert_eq!(faults(kind, sent.clone()), [field], "{sent}");
        }
        let company = json!({ "only_domain": "Northwind.Example", "lets_in": "everybody" });
        assert_eq!(faults(OutsideKind::Google, company), nothing);
    }

    fn saml() -> OutsideKind {
        OutsideKind::Saml(TheirSaml::default())
    }

    /// Refusal R68: people type their password at this address, so whoever reads it has to see where it leads.
    #[test]
    fn an_address_by_saml_that_looks_like_another_is_refused() {
        let nothing: [&str; 0] = [];
        let sent = |sent: Value| faults(saml(), json!({ "saml": sent }));
        let good = json!({
            "sign_in_address": "https://sso.northwind.example/in?of=people",
            "address_attribute": "mail",
            "name_attribute": null,
        });
        assert_eq!(sent(good), nothing);
        for bad in [
            "http://sso.northwind.example/in",
            "https://3405803783/in",
            "https://sso.northwind.example@evil.example/in",
            "https://SSO.northwind.example/in",
            "https://sso.northwind%2eexample/in",
            "https://sso.northwind.example\\@evil.example/in",
            "sso.northwind.example",
        ] {
            let found = sent(json!({ "sign_in_address": bad }));
            assert_eq!(found, ["saml.sign_in_address"], "{bad}");
        }
        let many = json!({ "certificates": vec!["a"; 11] });
        assert_eq!(sent(many), ["saml.certificates"]);
        let one = json!({ "certificates": ["a key"], "x": 1 });
        assert_eq!(sent(one), ["saml.certificates[0]", "saml.x"]);
    }

    const NOW: OffsetDateTime = datetime!(2026-12-30 12:00 UTC);

    fn one(of: u8, key: u8) -> TheirCertificate {
        TheirCertificate {
            der: vec![of],
            fingerprint: [of; 32],
            key: [key; 32],
            ends_at: datetime!(2031-02-09 12:00 UTC),
            added_at: None,
            last_signed_at: Some(NOW),
            last_tried_by: None,
            signs_people_in: true,
            key_may_be_known: false,
            added_by: None,
        }
    }

    fn sso(certificates: Vec<TheirCertificate>) -> TheirSaml {
        TheirSaml {
            issuer: Some("https://sso.northwind.example".to_owned()),
            sign_in: Some("https://sso.northwind.example/in".to_owned()),
            certificates,
            ..TheirSaml::default()
        }
    }

    /// What is to be done about one that was tried.
    fn told(server: &TheirSaml, on: bool) -> Vec<Value> {
        let kind = OutsideKind::Saml(server.clone());
        let login = OutsideLoginSettings {
            on,
            tried_at: Some(NOW),
            ..OutsideLoginSettings::new(OutsideLoginId::new(), kind, NOW)
        };
        as_told(to_do(server, &login, "", NOW))
    }

    fn as_told(notes: Vec<Note>) -> Vec<Value> {
        let notes = notes.iter().map(|note| serde_json::to_value(note).unwrap());
        notes.collect()
    }

    fn codes(notes: &[Value]) -> Vec<&str> {
        notes
            .iter()
            .map(|note| note["code"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn two_certificates_with_one_key_are_said_to_be_one() {
        let told = |certificates| told(&sso(certificates), false);
        assert_eq!(codes(&told(vec![one(1, 1), one(2, 2)])), [""; 0]);
        let twins = told(vec![one(1, 1), one(2, 2), one(3, 1)]);
        assert_eq!(codes(&twins), ["same_key"]);
        assert_eq!(codes(&told(Vec::new())), ["server_missing"]);
    }

    /// Refusal R69: of one that goes for another reason than its key, whoever has the key comes in by the other as before.
    #[test]
    fn what_a_certificate_leaves_behind_is_told() {
        let was = sso(vec![one(1, 1), one(2, 2), one(3, 1)]);
        let left = sso(vec![one(2, 2), one(3, 1)]);
        let after =
            |because, is: &TheirSaml, is_on| as_told(after_one_went(because, &was, is, is_on));
        let still = after(TakenBecause::Replaced, &left, true);
        assert_eq!(codes(&still), ["key_still_there"]);
        let [gone, twin] = [1, 3].map(|of| shown_fingerprint(&[of; 32]));
        let begins = format!("The certificate {gone} is gone, and {twin} has the same key");
        let detail = still[0]["detail"].as_str().unwrap();
        assert!(detail.starts_with(&begins), "{detail}");
        let all = after(TakenBecause::Replaced, &sso(vec![one(2, 2)]), true);
        assert_eq!(codes(&all), [""; 0]);
        for (is_on, says) in [(true, "has to sign in again"), (false, "while it is off")] {
            let known = after(TakenBecause::KeyMayBeKnown, &sso(vec![one(2, 2)]), is_on);
            assert_eq!(codes(&known), ["key_was_known"]);
            let detail = known[0]["detail"].as_str().unwrap();
            assert!(detail.contains(says), "{detail}");
            // Whoever took the key can still be in an app that keeps a session of its own.
            assert!(detail.contains("Apps are told nothing"), "{detail}");
            let fix = known[0]["fix"].as_str().unwrap();
            assert!(fix.ends_with("in the apps themselves."), "{fix}");
        }
    }

    /// One that is off lets nobody in, so of that no more is said than is so.
    #[test]
    fn other_logins_with_a_key_that_others_may_have_are_named() {
        let at = |title: &str, enabled| KeyStillAt {
            id: Uuid::nil(),
            title: title.to_owned(),
            enabled,
            certificates: vec![format!("{title}:01")],
        };
        let said = |others: &[KeyStillAt]| {
            let said = as_told(at_others(Some(others), "that key").into_iter().collect());
            let detail = said.first()?["detail"].as_str().unwrap();
            // What others chose is marked in the words, for whoever shows them to an agent.
            assert!(detail.contains('\u{fdd0}'), "{detail}");
            Some(detail.replace(['\u{fdd0}', '\u{fdd1}'], ""))
        };
        let on = "A certificate with that key is still at \"Staff\" (Staff:01) and \"Labs\" (Labs:01), so whoever has the key can come in there. Take it away there too.";
        let off = "A certificate with that key is still at \"Dentists\" (Dentists:01), where nobody comes in while it is off. Take it away there before it is turned on.";
        let (staff, labs) = (|| at("Staff", true), || at("Labs", true));
        let dentists = || at("Dentists", false);
        assert_eq!(said(&[]), None);
        assert_eq!(said(&[staff(), labs()]).unwrap(), on);
        assert_eq!(said(&[dentists()]).unwrap(), off);
        let both = said(&[staff(), dentists(), labs()]).unwrap();
        assert_eq!(both, format!("{on} {off}"));
        let unread = as_told(at_others(None, "that key").into_iter().collect());
        assert_eq!(codes(&unread), ["key_at_others"]);
    }

    #[test]
    fn a_login_that_goes_by_a_known_key_says_so_first() {
        let known = TheirCertificate {
            key_may_be_known: true,
            ..one(2, 2)
        };
        for (is_on, says) in [
            (true, "can come in as anybody"),
            (false, "before it is turned on"),
        ] {
            let said = told(&sso(vec![one(1, 1), known.clone()]), is_on);
            assert_eq!(codes(&said)[0], "known_key_here");
            let detail = said[0]["detail"].as_str().unwrap();
            let which = format!("Still there: {}. ", shown_fingerprint(&[2; 32]));
            assert!(
                detail.starts_with(&which) && detail.contains(says),
                "{detail}"
            );
            assert!(!codes(&told(&sso(vec![one(1, 1)]), is_on)).contains(&"known_key_here"));
        }
    }

    /// Refusal R69: before a certificate ends somebody is told, and of a new one that nobody can try it yet.
    #[test]
    fn a_certificate_that_ends_and_one_that_is_new_are_told_of() {
        let ends = TheirCertificate {
            ends_at: NOW + time::Duration::days(41),
            ..one(1, 1)
        };
        let soon = told(&sso(vec![ends.clone()]), true);
        assert_eq!(codes(&soon), ["certificate_ends"]);
        assert!(
            soon[0]["detail"]
                .as_str()
                .unwrap()
                .contains(" ends on 2027-02-09,")
        );
        let new = TheirCertificate {
            last_signed_at: None,
            ..one(2, 2)
        };
        let both = sso(vec![ends.clone(), new]);
        assert_eq!(codes(&told(&both, true)), ["certificate_not_used"]);
        assert_eq!(codes(&told(&both, false)), [""; 0]);
        let over = TheirCertificate {
            ends_at: NOW,
            ..ends
        };
        let over = told(&sso(vec![over]), true);
        assert!(over[0]["detail"].as_str().unwrap().contains(" ended on "));
    }

    #[test]
    fn a_login_by_saml_says_which_of_three_things_is_missing_and_then_to_try_it() {
        let told = |server: &TheirSaml| {
            let kind = OutsideKind::Saml(server.clone());
            let login = OutsideLoginSettings::new(OutsideLoginId::new(), kind, NOW);
            let notes = as_told(to_do(server, &login, "", NOW));
            let one = |of: &str| notes[0][of].as_str().unwrap().to_owned();
            (one("code"), one("detail"), one("fix"))
        };
        let mut server = TheirSaml::default();
        let (_, detail, fix) = told(&server);
        assert!(detail.contains("itself, the address where people sign in there, a certificate"));
        assert!(fix.contains("\"issuer\", \"sign_in_address\" in \"saml\", \"certificates\""));
        server.issuer = Some("https://sso.northwind.example".to_owned());
        server.certificates = vec![one(1, 1)];
        let (code, detail, _) = told(&server);
        assert_eq!(code, "server_missing");
        assert!(
            detail.ends_with("server: the address where people sign in there."),
            "{detail}"
        );
        server.sign_in = Some("https://sso.northwind.example/in".to_owned());
        assert_eq!(told(&server).0, "not_tried");
    }

    #[test]
    fn the_words_of_a_fault_are_in_two() {
        let fault = unfit("issuer", Unfit::KnownByName);
        assert!(fault.detail.ends_with("knows already."), "{}", fault.detail);
        assert!(fault.fix.starts_with("Choose it by name"), "{}", fault.fix);
    }
}

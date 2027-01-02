//! Apps that sign people in with SAML (ticket 32): what each is set up with, what its metadata says of it, and
//! what people are called there.

use axum::http::Method;
use hallkeep_core::{
    App, AppChange, AppId, MOST_SAML_ATTRIBUTES, MembershipId, NewSamlApp, Permission, Ref,
    SamlAddress, SamlAttribute, SamlCertificate, SamlCertificateText, SamlChange, SamlConnection,
    SamlDoes, SamlFailure, SamlMove, SamlNameAsked, SamlNameFormat, SamlNameFrom, SamlNameThere,
    SamlNamingChange, SamlPersonId, SamlPlanned, SamlSetup, SamlSigned, SamlSource, SamlUnfit,
    Spot, Thing, WantedSaml, saml_login_id, saml_signs_in_at, shown_fingerprint,
};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::approvals::words::{ONE_ACCOUNT, who_has_it_there, whose_it_was};
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, each, flag, object, text, wrong};
use crate::plans::words::{called, quoted};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route, an_id, page};
use crate::saml_keys::{closed_active, closed_for};
use crate::shown::{List, Note, Short, Who};
use crate::{Storage, rules};

/// So many of each are read. `saml-sign-in` says how many an app can have.
const MOST: usize = 100;
pub const LONGEST_METADATA_BODY: usize = 512 * 1024;
/// As long as the id of an app can be.
const LONGEST_ID: usize = 1024;
pub const AS_THE_APP_SAYS: &str =
    "Take it from the app's own settings page or its metadata, as it stands there.";

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::POST,
            "/saml/metadata",
            "read_saml_metadata",
            "Shows what the metadata of an app says, and saves nothing.",
            Permission::ManageApps,
            Shape::of::<MetadataShown>(),
            metadata,
        )
        .more("Nothing shows that it is the app's own, so look at the addresses: people are sent there, with who they are. Then add the app with what it says. An address is asked by Hallkeep itself, over https and in public networks, unless whoever runs it allows others.")
        .takes::<MetadataToRead>()
        .longest(LONGEST_METADATA_BODY),
        Route::inside(
            Method::POST,
            "/apps/{app}/saml/check",
            "check_saml_change",
            "Shows how an app with SAML would be connected after a change, and what else that would do. Nothing is changed.",
            Permission::ManageApps,
            Shape::of::<SamlChecked>(),
            check,
        )
        .takes::<SamlToCheck>(),
        Route::inside(
            Method::GET,
            "/apps/{app}/saml/people",
            "list_saml_person_ids",
            "Lists the people who were given an id of their own at an app with SAML.",
            Permission::Read,
            Shape::list_of::<PersonIdShown>(),
            person_ids,
        )
        .more("All others are called there by what the app's \"naming\" says.")
        .lists(&[]),
        Route::inside(
            Method::POST,
            "/apps/{app}/saml/people",
            "set_saml_person_id",
            "Gives somebody the id by which an app with SAML knows them already.",
            Permission::ManageApps,
            Shape::of::<PersonIdShown>(),
            set_person_id,
        )
        .more("Whoever has an id opens there what belongs to it. So one that was somebody else's is given only when everybody who had it is named in \"was\". Where somebody has it at another account of the service, \"at_other_accounts\" says whether they keep it.")
        .takes::<PersonIdToSet>(),
        Route::inside(
            Method::DELETE,
            "/apps/{app}/saml/people/{person}",
            "end_saml_person_id",
            "Takes somebody's own id at an app with SAML away.",
            Permission::ManageApps,
            Shape::of::<Who>(),
            end_person_id,
        )
        .more("They are called there again by what the app's \"naming\" says, and the app can take them for somebody new. The answer is who they are."),
    ]
}

/// What turning it off, or removing it, does not do.
pub const STAY_IN: &str = "Whoever is in it already stays in until it ends that itself: an app with SAML is told nothing.";

/// How an app is connected with SAML.
#[derive(Serialize, ToSchema)]
#[schema(as = Saml)]
pub struct SamlShown {
    /// What the app calls itself: its entity id.
    #[schema(example = "https://notes.example.com")]
    id: String,
    /// Where the app takes answers (assertion consumer service). The first is used where a sign-in names none.
    addresses: Vec<SamlAddressShown>,
    /// SHA-256 of each certificate that the app signs its requests with.
    #[schema(example = json!([]))]
    certificates: Vec<String>,
    /// Whether each request has to be signed with the key of one of them.
    #[schema(example = false)]
    checks_requests: bool,
    naming: SamlNamingShown,
    /// What the app is told of a person beside their name.
    attributes: Vec<SamlAttributeShown>,
    /// Which parts of an answer are signed: `both`, `answer` or `assertion`.
    #[schema(example = "both")]
    signed: &'static str,
    /// Whether people get in also where the app asks for a way to sign in, or for a kind of name, that it does
    /// not get. The answer says of both what is so.
    #[schema(example = false)]
    answers_anyway: bool,
}

/// Where an app takes answers.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlAddress)]
pub struct SamlAddressShown {
    #[schema(example = "https://notes.example.com/saml")]
    address: String,
    /// What the app's metadata calls it by.
    #[schema(required = true, example = json!(null))]
    number: Option<u16>,
}

/// What people are called at the app.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlNaming)]
pub struct SamlNamingShown {
    /// `unspecified`, `email` or `persistent`.
    #[schema(example = "email")]
    format: &'static str,
    /// `address`, or `permanent_id`: the one that never changes.
    #[schema(example = "address")]
    from: &'static str,
    /// Within what the names are unique (`NameQualifier`).
    #[schema(required = true, example = json!(null))]
    within: Option<String>,
    /// For whom they are (`SPNameQualifier`).
    #[schema(required = true, example = json!(null))]
    meant_for: Option<String>,
}

/// Something that the app is told of a person.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlAttribute)]
pub struct SamlAttributeShown {
    /// As the app wants it.
    #[schema(example = "email")]
    name: String,
    /// `permanent_id`, `address`, `name`, `given_name`, `family_name`, `groups` or `roles`.
    #[schema(example = "address")]
    from: &'static str,
}

impl From<SamlConnection> for SamlShown {
    fn from(saml: SamlConnection) -> Self {
        let addresses = saml.addresses.into_iter().map(|one| SamlAddressShown {
            address: one.address,
            number: one.number,
        });
        let attributes = saml.attributes.into_iter().map(|one| SamlAttributeShown {
            name: one.name,
            from: one.from.as_str(),
        });
        let certificates = saml.certificates.iter();
        Self {
            id: saml.id,
            addresses: addresses.collect(),
            certificates: certificates
                .map(|one| shown_fingerprint(&one.fingerprint))
                .collect(),
            checks_requests: saml.checks_requests,
            naming: SamlNamingShown {
                format: saml.naming.format.as_str(),
                from: saml.naming.from.as_str(),
                within: saml.naming.within,
                meant_for: saml.naming.meant_for,
            },
            attributes: attributes.collect(),
            signed: saml.signed.as_str(),
            answers_anyway: saml.answers_anyway,
        }
    }
}

/// What the app's own settings page asks for. Most take the metadata and find the rest in it.
#[derive(Serialize, ToSchema)]
pub struct SamlSettings {
    /// What the organization's login calls itself: its entity id, or issuer.
    #[schema(example = "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    pub id: String,
    /// Where the app sends people to sign in (single sign-on service), by redirect or by POST.
    #[schema(
        example = "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
    )]
    pub sign_in_address: String,
    /// Where all of this is as metadata, for an app that reads it.
    #[schema(example = "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    pub metadata_address: String,
    /// The one that signs what this app is told is the first. An app that takes two gets both, and goes on working
    /// when the key is changed. Empty while there is no key, or none that opens.
    pub certificates: Vec<CertificateShown>,
}

/// A certificate.
#[derive(Clone, Serialize, ToSchema)]
#[schema(as = SamlCertificate)]
pub struct CertificateShown {
    #[schema(example = "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n")]
    pem: String,
    /// SHA-256 over it, by which one is told from another.
    #[schema(example = "AB:CD:EF")]
    fingerprint: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2032-01-09T12:00:00Z")]
    ends_at: OffsetDateTime,
}

impl From<SamlCertificateText> for CertificateShown {
    fn from(text: SamlCertificateText) -> Self {
        Self {
            pem: text.pem,
            fingerprint: shown_fingerprint(&text.fingerprint),
            ends_at: text.ends_at,
        }
    }
}

/// What an app's settings page is told of the organization's login, for one that uses SAML. It is told beside
/// the app, so where it cannot be read the app is shown all the same. With it comes what is to be known of the key
/// that signs for this app.
pub async fn settings<S: Storage>(call: &Call<S>, app: &App) -> Option<(SamlSettings, Vec<Note>)> {
    app.saml()?;
    let keys = match call.storage.saml_keys(&call.by).await {
        Ok(keys) => keys,
        Err(error) => {
            tracing::warn!(code = "saml_keys_not_read", %error, "The certificates for SAML could not be read, so an app is shown without them.");
            return None;
        }
    };
    let (told, notes) = match &keys {
        Some(keys) => {
            let mut told = call.saml.told(keys);
            let own = keys.signs_for(app.id).unwrap_or(keys.active());
            let stays = own.id != keys.active().id;
            let signs = told.iter().any(|(id, _)| *id == own.id);
            told.sort_by_key(|(id, _)| *id != own.id);
            let mut notes = Vec::new();
            if !signs {
                notes.push(if stays {
                    closed_for(&quoted(&app.title))
                } else {
                    let open: Vec<_> = told.iter().map(|(id, _)| *id).collect();
                    closed_active(keys, &open, call.organization())
                });
            }
            if stays && !told.iter().any(|(id, _)| *id == keys.active().id) {
                notes.push(Note::new(
                    "saml_app_stays",
                    "This app is still answered with the key from before. The key that signs now does not open, so its certificate is not here.",
                    format!("Do not put the app on the key that signs. \"GET /api/v1/organizations/{}/saml\" says what to do about that key.", call.organization()),
                ));
            } else if stays {
                notes.push(Note::new(
                    "saml_app_stays",
                    "This app is still answered with the key from before. The certificate of the one that signs now is the last here.",
                    format!("Put that one into the app, and then say so: \"POST /api/v1/organizations/{}/saml/keys/{}/sign\" with \"app\": \"{}\".", call.organization(), keys.active().id, app.name),
                ));
            }
            (told, notes)
        }
        None => (Vec::new(), Vec::new()),
    };
    let certificates = told.into_iter().map(|(_, text)| text.into());
    let id = saml_login_id(&call.issuer, call.by.organization());
    let settings = SamlSettings {
        sign_in_address: saml_signs_in_at(&id),
        metadata_address: id.clone(),
        id,
        certificates: certificates.collect(),
    };
    Some((settings, notes))
}

/// How to connect an app with SAML.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what `add` reads")]
pub struct SamlToAdd {
    /// What the app calls itself: its entity id.
    #[schema(max_length = 1024)]
    id: String,
    /// Where the app takes answers (assertion consumer service). People are sent there with who they are. The
    /// first is used where a sign-in names none.
    #[schema(min_items = 1, max_items = 100)]
    addresses: Vec<SamlAddressToSet>,
    /// Those that the app signs its requests with, each in PEM. They count only with `checks_requests`.
    #[schema(max_items = 10, nullable = false)]
    certificates: Option<Vec<String>>,
    /// Whether each request has to be signed with the key of one of them. Without this, false. Only for an app
    /// that sends its requests by redirect: one that posts them signs inside the document, which Hallkeep does
    /// not check, and nobody would get in. Answers go to a registered address either way.
    #[schema(nullable = false)]
    checks_requests: Option<bool>,
    #[schema(nullable = false)]
    naming: Option<SamlNamingToSet>,
    /// What the app is told of a person beside their name.
    #[schema(max_items = 50, nullable = false)]
    attributes: Option<Vec<SamlAttributeToSet>>,
    /// Which parts of an answer are signed: `both`, `answer` or `assertion`. Without this, `both`.
    #[schema(nullable = false)]
    signed: Option<String>,
    /// For an app that cannot be told to ask for less: with true, people get in also where it asks for a second
    /// step, for another way to sign in or for another kind of name than they have. Whom your own rules let in
    /// stays the same. Without this, false.
    #[schema(nullable = false)]
    answers_anyway: Option<bool>,
    /// Another app has or had this id, and this one is another account at the service, with people of its own,
    /// such as a second workspace. Without this the two count as one: whoever has a name at the one is the same
    /// person at the other. It cannot be taken back. It is over when one of the two gets another address or
    /// id. A name that somebody has at the other one takes a role that reaches them here too, and at one address it is
    /// one person's.
    #[schema(nullable = false)]
    another_account: Option<bool>,
}

/// What to change of how an app is connected with SAML.
#[derive(ToSchema)]
#[schema(example = json!({ "addresses": [{ "address": "https://notes.example.com/saml" }] }))]
#[allow(
    dead_code,
    reason = "it describes what `check` and `change` in `apps` read"
)]
pub struct SamlToChange {
    /// An app whose people were given ids by hand, or that was said to be another account, keeps its id.
    #[schema(max_length = 1024, nullable = false)]
    id: Option<String>,
    /// All of them, in their order: those that are left out stop working.
    #[schema(min_items = 1, max_items = 100, nullable = false)]
    addresses: Option<Vec<SamlAddressToSet>>,
    /// All of them, each in PEM. For one that the app has already, its fingerprint is enough.
    #[schema(max_items = 10, nullable = false)]
    certificates: Option<Vec<String>>,
    /// Only for an app that sends its requests by redirect: one that posts them signs inside the document,
    /// which Hallkeep does not check, and nobody would get in.
    #[schema(nullable = false)]
    checks_requests: Option<bool>,
    /// Whoever is called something else is somebody else to the app.
    #[schema(nullable = false)]
    naming: Option<SamlNamingToSet>,
    /// All of them.
    #[schema(max_items = 50, nullable = false)]
    attributes: Option<Vec<SamlAttributeToSet>>,
    /// `both`, `answer` or `assertion`.
    #[schema(nullable = false)]
    signed: Option<String>,
    /// For an app that cannot be told to ask for less: with true, people get in also where it asks for a second
    /// step, for another way to sign in or for another kind of name than they have. Whom your own rules let in
    /// stays the same. False counts from the next sign-in on.
    #[schema(nullable = false)]
    answers_anyway: Option<bool>,
    /// With true, it is another account at its service than every app that has or had its id, with people of
    /// its own. It cannot be taken back.
    #[schema(nullable = false)]
    another_account: Option<bool>,
}

/// The same as for the change itself.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what `check` reads")]
pub struct SamlToCheck {
    saml: SamlToChange,
}

/// Where an app takes answers.
#[derive(ToSchema)]
#[schema(example = json!({ "address": "https://notes.example.com/saml" }))]
#[allow(dead_code, reason = "it describes what `Sent::read` reads")]
pub struct SamlAddressToSet {
    /// Exactly as the app has it, since it compares it.
    #[schema(max_length = 1024)]
    address: String,
    /// What the app's metadata calls it by (`index`), for one whose requests give only that.
    #[schema(nullable = false)]
    number: Option<u16>,
}

/// What people are called at the app. Without any of it, their address.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what `Sent::read` reads")]
pub struct SamlNamingToSet {
    /// `unspecified`, `email` or `persistent`. Without it, the one that goes with `from`.
    #[schema(nullable = false)]
    format: Option<String>,
    /// `address`, or `permanent_id`: the one that never changes.
    #[schema(nullable = false)]
    from: Option<String>,
    /// Within what the names are unique (`NameQualifier`). Few apps ask for it.
    #[schema(max_length = 1024)]
    within: Option<String>,
    /// For whom they are (`SPNameQualifier`). Few apps ask for it.
    #[schema(max_length = 1024)]
    meant_for: Option<String>,
}

/// Something that the app is told of a person.
#[derive(ToSchema)]
#[schema(example = json!({ "name": "email", "from": "address" }))]
#[allow(dead_code, reason = "it describes what `Sent::read` reads")]
pub struct SamlAttributeToSet {
    /// As the app wants it.
    #[schema(max_length = 256)]
    name: String,
    /// `permanent_id`, `address`, `name`, `given_name`, `family_name`, `groups` or `roles`.
    from: String,
}

/// One of the words that something can be.
fn word<T: Copy>(value: &Value, all: &[T], as_str: fn(T) -> &'static str) -> Read<T> {
    let sent = text(value)?;
    let words: Vec<_> = all.iter().map(|one| as_str(*one)).collect();
    let found = all.iter().find(|one| as_str(**one) == sent);
    found.copied().map_or_else(
        || {
            wrong(
                "This is none of the words that there are for it.",
                format!("Give one of these: {}.", words.join(", ")),
            )
        },
        Ok,
    )
}

fn owned(value: &Value) -> Read<String> {
    text(value).map(str::to_owned)
}

fn address(value: &Value) -> Read<SamlAddress> {
    object(value, |one| {
        let address = one.need("address", "\"https://notes.example.com/saml\"", owned);
        let number = one.may("number", |value| {
            let number = value.as_u64().and_then(|number| u16::try_from(number).ok());
            number.map_or_else(
                || {
                    wrong(
                        "This has to be a whole number from 0 to 65535.",
                        "Give the \"index\" that the app's metadata has for the address, or leave it out.",
                    )
                },
                Ok,
            )
        });
        let address = address?;
        Some(SamlAddress { address, number })
    })
}

fn attribute(value: &Value) -> Read<SamlAttribute> {
    object(value, |one| {
        let name = one.need("name", "\"email\"", owned);
        let from = one.need("from", "\"address\"", |value| {
            word(value, SamlSource::ALL, SamlSource::as_str)
        });
        Some(SamlAttribute {
            name: name?,
            from: from?,
        })
    })
}

/// What was sent of a connection. It is not held against what the app is yet.
#[derive(Default)]
pub struct Sent {
    /// Without the naming, of which a part can be sent.
    change: SamlChange,
    naming: SamlNamingChange,
}

impl Sent {
    /// `had` is the app's certificates until now.
    pub fn read(part: &mut Fields, had: &[SamlCertificate], setup: &dyn SamlSetup) -> Self {
        let certificate = |value: &Value| {
            let text = text(value)?;
            let is_it = |one: &&SamlCertificate| shown_fingerprint(&one.fingerprint) == text.trim();
            if let Some(one) = had.iter().find(is_it) {
                return Ok(one.clone());
            }
            setup.certificate(text).or_else(|why| {
                wrong(
                    why,
                    "Give the certificate itself, in PEM, with its first and its last line. A fingerprint is enough only for one that this app has.",
                )
            })
        };
        let fewer = "Leave out those that the app no longer uses.";
        let id = part.may("id", owned);
        let addresses = part.may("addresses", |value| each(value, MOST, fewer, address));
        let certificates = part.may("certificates", |value| {
            each(value, MOST, fewer, certificate)
        });
        let checks_requests = part.may("checks_requests", flag);
        let mut sent = Self::default();
        part.part("naming", |naming| {
            sent.naming.format = naming.may("format", |value| {
                word(value, SamlNameFormat::ALL, SamlNameFormat::as_str)
            });
            sent.naming.from = naming.may("from", |value| {
                word(value, SamlNameFrom::ALL, SamlNameFrom::as_str)
            });
            sent.naming.within = naming.may_end("within", owned);
            sent.naming.meant_for = naming.may_end("meant_for", owned);
        });
        sent.change = SamlChange {
            id,
            addresses,
            certificates,
            checks_requests,
            naming: None,
            attributes: part.may("attributes", |value| {
                each(value, MOST_SAML_ATTRIBUTES, fewer, attribute)
            }),
            signed: part.may("signed", |value| {
                word(value, SamlSigned::ALL, SamlSigned::as_str)
            }),
            answers_anyway: part.may("answers_anyway", flag),
            another_account: part.may("another_account", flag).unwrap_or(false),
        };
        sent
    }

    /// What it changes of a connection, which then holds together.
    fn of(
        self,
        was: &SamlConnection,
        setup: &dyn SamlSetup,
    ) -> Result<(SamlChange, SamlConnection), Problem> {
        let change = SamlChange {
            naming: Some(was.naming.changed(&self.naming)),
            ..self.change
        };
        let (becomes, _) = was.changed(&change);
        setup.fits(&becomes).map_err(|why| {
            let found = match why.field {
                "addresses" => unfit_addresses(&becomes, setup),
                _ => Vec::new(),
            };
            let fault = |field, detail| {
                let field = format!("saml.{field}");
                Fault::new(field, Code::ValueWrong, detail, AS_THE_APP_SAYS)
            };
            if found.is_empty() {
                return Problem::from(fault(why.field.to_owned(), why.detail));
            }
            let found = found.into_iter();
            Problem::faults(
                found
                    .map(|(at, detail)| fault(format!("addresses[{at}]"), detail))
                    .collect(),
            )
        })?;
        Ok((change, becomes))
    }
}

/// Which of the addresses cannot be, and why: each that cannot be by itself, or else the first that does not go
/// with those before it. None when it is not about one of them.
fn unfit_addresses(connection: &SamlConnection, setup: &dyn SamlSetup) -> Vec<(usize, String)> {
    let all = &connection.addresses;
    // The rest fits already, and would be read again for each.
    let usual = SamlConnection {
        id: connection.id.clone(),
        ..SamlConnection::unsaid()
    };
    let why = |some: &[SamlAddress]| {
        let with = SamlConnection {
            addresses: some.to_vec(),
            ..usual.clone()
        };
        let why = setup.fits(&with).err();
        why.filter(|why| why.field == "addresses")
            .map(|why| why.detail)
    };
    let alone = all.iter().enumerate();
    let alone: Vec<_> = alone
        .filter_map(|(at, one)| Some((at, why(std::slice::from_ref(one))?)))
        .collect();
    if !alone.is_empty() {
        return alone;
    }
    let first = (0..all.len()).find_map(|at| Some((at, why(all.get(..=at)?)?)));
    first.into_iter().collect()
}

/// What an app has beside its connection, whichever that is.
pub struct Basics {
    pub name: String,
    pub title: String,
    pub launch_address: Option<String>,
    pub needs_full_name: bool,
    pub template: Option<String>,
}

/// Adds an app, with the organization's first key for SAML if there is none. Beside it, whether it was made
/// before, and what is to be known of others with its id.
pub async fn add<S: Storage>(
    call: &Call<S>,
    basics: Basics,
    sent: Sent,
) -> Result<(App, bool, Option<Note>), Problem> {
    let (change, connection) = sent.of(&SamlConnection::unsaid(), &*call.saml)?;
    let new = NewSamlApp {
        name: basics.name,
        title: basics.title,
        launch_address: basics.launch_address,
        needs_full_name: basics.needs_full_name,
        connection,
        another_account: change.another_account,
        template: basics.template,
    };
    let key = crate::saml_keys::new_key(call).await?;
    let once = call.once.as_ref();
    let made = call
        .storage
        .add_saml_app(&call.by, &new, &key, once, call.now);
    let made = made.await.map_err(failed)?;
    let before = matches!(made, hallkeep_core::Made::Before(_));
    let id = Ref::Id(made.into_inner().app.id);
    let app = call.storage.app(&call.by, &id).await.map_err(failed)?;
    let note = if new.another_account {
        None
    } else {
        about_same_id(&others_called(call, &app, &new.connection.id).await)
    };
    Ok((app, before, note))
}

/// What an app calls itself, to look for.
pub fn id_to_find(value: &Value) -> Read<String> {
    let id = text(value)?;
    if id.is_empty() || id.contains('\0') || id.chars().count() > LONGEST_ID {
        return wrong(
            "No app calls itself this.",
            "Give it as the app has it: its entity id.",
        );
    }
    Ok(id.to_owned())
}

/// The titles of the other apps with this id. The app is there already, so it is no failure when they cannot
/// be read.
async fn others_called<S: Storage>(call: &Call<S>, app: &App, id: &str) -> Vec<String> {
    let same = call.storage.saml_apps_called(call.by.organization(), id);
    match same.await {
        Ok(same) => {
            let others = same.into_iter().filter(|one| one.app.id != app.id);
            others.map(|one| one.app.title).collect()
        }
        Err(error) => {
            tracing::warn!(code = "saml_apps_not_read", %error, "Which apps have the same id could not be read, so whoever added one is not told.");
            Vec::new()
        }
    }
}

/// Another app here that calls itself the same.
#[derive(Serialize, ToSchema)]
pub struct SameSamlId {
    #[serde(flatten)]
    app: Short,
    /// Whether a person said that the two are two accounts at their service, each with people of its own.
    /// Otherwise they count as one: whoever has a name at one is the same person at the other.
    #[schema(example = false)]
    another_account: bool,
}

/// They are told beside the app, so where they cannot be read it is shown all the same.
pub async fn same_id<S: Storage>(call: &Call<S>, app: &App) -> Option<Vec<SameSamlId>> {
    app.saml()?;
    match call.storage.saml_same_id(&call.by, app.id).await {
        Ok(same) => {
            let each = same.into_iter().map(|(app, another_account)| SameSamlId {
                app: Short::of(app, AppId::as_uuid),
                another_account,
            });
            Some(each.collect())
        }
        Err(error) => {
            tracing::warn!(code = "saml_apps_not_read", %error, "Which apps have the same id could not be read, so an app is shown without them.");
            None
        }
    }
}

/// What goes for people when apps have one id, which nobody may have meant.
fn about_same_id(others: &[String]) -> Option<Note> {
    let others: Vec<_> = others.iter().map(|title| quoted(title)).collect();
    let (few, more) = others.split_at(others.len().min(3));
    let more = match more.len() {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    (!few.is_empty()).then(|| Note::new(
        "saml_id_shared",
        format!("This id is also that of {}{more}. They count as the same app: whoever has a name at one of them is the same person at the others. A request to sign in that does not say where its answer goes is refused.", few.join(", ")),
        "If this one is another account at the service, with people of its own, say so before anybody opens it: \"another_account\": true.",
    ))
}

/// Changes how an app is connected. Gives the app as it is then, and what else that did.
pub async fn change<S: Storage>(
    call: &Call<S>,
    app: App,
    others: &AppChange,
    sent: Sent,
) -> Result<(App, Vec<Note>), Problem> {
    let Some(was) = app.saml() else {
        return Err(SamlFailure::AnotherWay.into());
    };
    if *others != AppChange::default() {
        return Err(Fault::new(
            "saml",
            Code::ValueWrong,
            "How the app uses SAML is changed by itself, and something else was sent with it. Nothing was changed.",
            "Send \"saml\" alone, and the rest in a request of its own.",
        )
        .into());
    }
    let (change, _) = sent.of(was, &*call.saml)?;
    let id = Ref::Id(app.id);
    let does = call.storage.saml_would(&call.by, &id, &change).await;
    let does = does.map_err(failed)?;
    // What was held together above is this version, and the store does not look at that again.
    let version = call.version.or(Some(app.version));
    let changed = call
        .storage
        .change_saml_app(&call.by, &id, version, &change);
    let changed = changed.await.map_err(failed)?;
    let app = App {
        version: changed.version,
        connection: hallkeep_core::AppConnection::Saml(Box::new(changed.connection)),
        ..app
    };
    let whose = Whose {
        organization: call.organization(),
        app: &app.name,
    };
    let notes = about(&does, true, &whose);
    Ok((app, notes))
}

/// The app that a change is of, as a request names it.
struct Whose<'a> {
    organization: &'a str,
    app: &'a str,
}

/// What a change brings with it, in words: the same before it is done and after.
fn about(does: &SamlDoes, is_done: bool, whose: &Whose<'_>) -> Vec<Note> {
    let notes = [
        about_same_id(&does.same_id),
        about_move(&does.moves, is_done, whose),
        about_names(does.renamed, is_done),
    ];
    notes.into_iter().flatten().collect()
}

/// The same for an app in a plan, with what to write into the file. A file says that something is another account
/// only of what it makes or moves, so once that is done it is said beside the file.
pub fn about_planned(one: &SamlPlanned, is_done: bool) -> Vec<Note> {
    let table = format!("[apps.{}.saml]", one.name);
    let whose = Whose {
        organization: "{organization}",
        app: &one.name,
    };
    let mut notes = about(&one.does, is_done, &whose);
    let one_address = one.does.moves.one_address;
    for note in &mut notes {
        note.detail = format!(
            "About the app {}: {}",
            called(&one.title, &one.name),
            note.detail
        );
        note.fix = match note.code {
            "saml_names_meet" => continue,
            // What a file can say does not help there.
            "another_account_over" if one_address => continue,
            "saml_names_changed" => format!(
                "Look at the app's own list of people for what it calls them. The way back is \"naming\" under {table} as it was, before they open the app again."
            ),
            _ if is_done => "If it is another account at the service, with people of its own, say so of the app by itself, before anybody opens it: \"another_account\": true. A file says that only of an app that it makes or gives another id or address.".to_owned(),
            _ => format!(
                "If it is another account at the service, with people of its own, write another_account = true under {table}."
            ),
        };
    }
    notes
}

/// See [`answered_anyway`], for an app that a file has.
pub fn answered_anyway_by_file(title: &str, name: &str) -> Note {
    Note {
        fix: format!(
            "Once the app asks for nothing more than it gets, write answers_anyway = false under [apps.{name}.saml]. That counts from the next sign-in on."
        ),
        ..answered_anyway(title)
    }
}

/// What the settings of an app in a file are held to, each by itself, so that everything that is wrong is told
/// at once. What takes two of them, `work_out` looks at.
pub fn unfit(saml: &WantedSaml, setup: &dyn SamlSetup) -> Vec<(Spot, SamlUnfit)> {
    let usual = SamlConnection {
        id: "https://app.example.com".to_owned(),
        addresses: vec![SamlAddress {
            address: "https://app.example.com/saml".to_owned(),
            number: None,
        }],
        ..SamlConnection::unsaid()
    };
    let one = |spot: Option<Spot>, change: SamlChange| {
        let (connection, _) = usual.changed(&change);
        Some((spot?, setup.fits(&connection).err()?))
    };
    let unsaid = SamlChange::default;
    let naming = saml.naming.as_ref();
    let each = [
        one(
            saml.id.as_ref().map(|one| one.spot),
            SamlChange {
                id: saml.id.as_ref().map(|one| one.is.clone()),
                ..unsaid()
            },
        ),
        one(
            saml.addresses.as_ref().map(|one| one.spot),
            SamlChange {
                addresses: saml.addresses.as_ref().map(|one| one.is.clone()),
                ..unsaid()
            },
        ),
        one(
            saml.certificates.as_ref().map(|one| one.spot),
            SamlChange {
                certificates: saml.certificates.as_ref().map(|one| one.is.clone()),
                ..unsaid()
            },
        ),
        one(
            naming.map(|one| one.spot),
            SamlChange {
                naming: naming.map(|one| usual.naming.changed(&one.is)),
                ..unsaid()
            },
        ),
        one(
            saml.attributes.as_ref().map(|one| one.spot),
            SamlChange {
                attributes: saml.attributes.as_ref().map(|one| one.is.clone()),
                ..unsaid()
            },
        ),
    ];
    each.into_iter().flatten().collect()
}

/// What an app no longer gets that is answered whatever it asks for. It is said as long as that is so.
pub fn answered_anyway(app: &str) -> Note {
    Note::new(
        "saml_answered_anyway",
        format!(
            "If {} asks for a second step, for another way to sign in or for another kind of name, people get in without that, unless your own rules ask for it.",
            quoted(app)
        ),
        "Once the app asks for nothing more than it gets, change \"saml.answers_anyway\" to false. That counts from the next sign-in on.",
    )
}

/// An app that is told another name takes whoever comes for somebody else.
fn about_names(renamed: u32, is_done: bool) -> Option<Note> {
    let who = match renamed {
        0 => return None,
        1 => "1 person whom the app knows".to_owned(),
        renamed => format!("{renamed} people whom the app knows"),
    };
    let are = match (is_done, renamed) {
        (false, _) => "would be",
        (true, 1) => "is",
        (true, _) => "are",
    };
    Some(Note::new(
        "saml_names_changed",
        format!(
            "{who} {are} called something else there from now on. An app often takes that for somebody else: for somebody new, or for whoever has that name there already."
        ),
        "Look at the app's own list of people for what it calls them. The way back is \"saml.naming\" as it was, before they open the app again.",
    ))
}

/// Who waits where two apps come to one place, and of how many it was said that they are two accounts: before it is
/// done or after.
fn about_move(does: &SamlMove, is_done: bool, whose: &Whose<'_>) -> Option<Note> {
    let is_over = does.apps > 0;
    let ends = match (is_done, does.apps) {
        (_, 0) if does.people == 0 && !does.of_others => return None,
        (_, 0) if does.at.is_empty() => "With this it is in one place with another app.".to_owned(),
        (_, 0) => format!("With this it is in one place with {}.", each_of(&does.at)),
        (false, 1) => {
            "With this address the word ends that 1 other app is another account.".to_owned()
        }
        (false, apps) => {
            format!("With this address the word ends that {apps} other apps are other accounts.")
        }
        (true, 1) => {
            "With this address the word ended that 1 other app is another account.".to_owned()
        }
        (true, apps) => {
            format!("With this address the word ended that {apps} other apps are other accounts.")
        }
    };
    let people = match does.people {
        0 if does.of_others => "By what people are called in this organization, nobody has a name that somebody else has there.".to_owned(),
        0 => "Nobody has a name that somebody else has there.".to_owned(),
        people => {
            let mut who = does.who.iter().map(|one| quoted(one)).collect::<Vec<_>>().join(", ");
            let named = u32::try_from(does.who.len()).unwrap_or(u32::MAX);
            let more = people.saturating_sub(named);
            if more > 0 {
                who += &format!(" and {more} more");
            }
            format!(
                "This app and {} know different people by one name: {who}. They cannot sign in at these apps until somebody says whose it is.",
                each_of(&does.at)
            )
        }
    };
    let others = if does.of_others {
        " But people come to these apps from other organizations too, or can. What somebody is called there is not known here, so that is not counted, and there can be some whom it stops."
    } else {
        ""
    };
    let request = format!(
        "\"POST /api/v1/organizations/{}/apps/{}/saml/people\"",
        whose.organization, whose.app
    );
    let fix = if is_over && !does.one_address {
        "If it still is another account, with people of its own, say so again: \"another_account\": true.".to_owned()
    } else if does.people == 0 {
        format!("If somebody cannot sign in there, give them another id with {request}.")
    } else {
        let own = if does.one_address {
            " Saying that the two are two accounts does not help: at one address a name is one person's. An address of its own does."
        } else {
            " Where the two are two accounts, both can keep it, once the same request says so."
        };
        format!(
            "Say whose it is: {request} gives it to one of them, and the other one needs another id there. An admin can say it, or an owner where one of them is an owner.{own}"
        )
    };
    let code = if is_over {
        "another_account_over"
    } else {
        "saml_names_meet"
    };
    Some(Note::new(code, format!("{ends} {people}{others}"), fix))
}

/// The first few titles.
fn each_of(titles: &[String]) -> String {
    let (few, more) = titles.split_at(titles.len().min(3));
    let few = few.iter().map(|one| quoted(one)).collect::<Vec<_>>();
    match more.len() {
        0 => few.join(" and "),
        more => format!("{} and {more} more", few.join(", ")),
    }
}

/// How an app would be connected after a change.
#[derive(Serialize, ToSchema)]
pub struct SamlChecked {
    /// As it would be.
    saml: SamlShown,
    /// Of so many other apps with its id it was said that they are other accounts, which would be over.
    #[schema(example = 0)]
    accounts_over: u32,
    /// So many people have a name that somebody else has at an app with the same id or address, and could sign in to
    /// neither until somebody says whose it is, also with "another_account" where the address is the same. It goes by what people are called in this organization. What they are called in
    /// another is not known here, and a note says so where one of these apps is or was open to one.
    #[schema(example = 0)]
    people_who_would_wait: u32,
    /// The same in words. Often there is nothing.
    notes: Vec<Note>,
}

async fn check<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = call.reference("app", AppId::from_uuid, Thing::App)?;
    let was = call.storage.saml_app(&call.by, &wanted).await;
    let mut body = std::mem::take(&mut call.body);
    // What was sent wrong is told also of an app that uses something else.
    let had = was.as_ref().map(|was| was.connection.certificates.clone());
    body.has_to_be_there("saml", "{\"signed\": \"both\"}");
    let had = had.unwrap_or_default();
    let sent = body.part("saml", |saml| Sent::read(saml, &had, &*call.saml));
    body.done(Some(()))?;
    let was = was.map_err(failed)?;
    let (change, becomes) = sent.of(&was.connection, &*call.saml)?;
    let id = Ref::Id(was.app.id);
    let does = call.storage.saml_would(&call.by, &id, &change).await;
    let does = does.map_err(failed)?;
    let whose = Whose {
        organization: call.organization(),
        app: &was.app.name,
    };
    let mut notes = about(&does, false, &whose);
    if becomes.answers_anyway && !was.connection.answers_anyway {
        notes.push(answered_anyway(&was.app.title));
    }
    Ok(Answer::of(&SamlChecked {
        saml: becomes.into(),
        accounts_over: does.moves.apps,
        people_who_would_wait: does.moves.people,
        notes,
    }))
}

/// The metadata of an app or of a login server, itself or where it is.
#[derive(ToSchema)]
#[schema(example = json!({ "text": "<EntityDescriptor ..." }))]
#[allow(dead_code, reason = "it describes what `metadata` reads")]
pub struct MetadataToRead {
    /// The whole of it.
    #[schema(max_length = 262144, nullable = false)]
    text: Option<String>,
    /// Where it is, in place of `text`.
    #[schema(max_length = 2000, nullable = false)]
    address: Option<String>,
}

/// What the metadata of an app says that matters here.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlMetadata)]
pub struct MetadataShown {
    /// What the app calls itself.
    #[schema(example = "https://notes.example.com")]
    id: String,
    /// Where it takes answers, the usual one first.
    addresses: Vec<SamlAddressShown>,
    /// Those that it signs with. They matter only for an app whose requests are checked.
    certificates: Vec<CertificateShown>,
    /// Whether it says that it signs its requests.
    #[schema(example = false)]
    signs_requests: bool,
    /// The kinds of name that it says it takes: `unspecified`, `email`, `persistent`, `transient` (a new one at
    /// each sign-in) or `other`. Some apps ask for the first.
    #[schema(example = json!(["email"]))]
    name_formats: Vec<&'static str>,
    /// What to add it with, so that it gets the first of those that there is here.
    naming: NamingToAdd,
    /// The apps here that call themselves the same. Added beside them it counts as the same app, unless
    /// `another_account` says that it has people of its own.
    same_id: Vec<Short>,
    /// Whether what it asks for could keep everybody out. Often there is nothing.
    notes: Vec<Note>,
}

/// What people are to be called at an app, as its metadata wants it.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlNamingToAdd)]
pub struct NamingToAdd {
    /// `email` or `persistent`.
    #[schema(example = "email")]
    format: &'static str,
    /// `address`, or `permanent_id`: the one that never changes.
    #[schema(example = "address")]
    from: &'static str,
}

/// How to add an app that takes these kinds of name, and what to know before.
fn as_it_asks(names: &[SamlNameAsked]) -> (NamingToAdd, Option<Note>) {
    let made = names.iter().find_map(|one| match one {
        SamlNameAsked::Persistent => Some((SamlNameFormat::Persistent, SamlNameFrom::PermanentId)),
        SamlNameAsked::Email | SamlNameAsked::Unspecified => {
            Some((SamlNameFormat::Email, SamlNameFrom::Address))
        }
        SamlNameAsked::Transient | SamlNameAsked::Other => None,
    });
    let (format, from) = made.unwrap_or((SamlNameFormat::Email, SamlNameFrom::Address));
    let naming = NamingToAdd {
        format: format.as_str(),
        from: from.as_str(),
    };
    const FIX: &str = "Have the app ask for emailAddress or persistent, in its own settings or as the NameIDFormat of its metadata, and read that again before you add it: what is said here of adding it is for what it asks for now. If it cannot be told to, add it with \"answers_anyway\": true, and look whether the app takes the name that it gets.";
    let note = match names.first() {
        None => Note::new(
            "saml_name_format_not_said",
            "The metadata does not say which kind of name the app asks for. Most take what they get. Some ask for a new name at each sign-in (transient) then, which is not made here, and nobody gets in to those.",
            FIX,
        ),
        Some(SamlNameAsked::Transient) => Note::new(
            "saml_name_format_not_made",
            "The app says first that it takes a new name at each sign-in (transient), which is not made here. If it asks for that, nobody gets in.",
            FIX,
        ),
        Some(SamlNameAsked::Other) => Note::new(
            "saml_name_format_not_made",
            "The app says first that it takes a kind of name that is not made here. If it asks for that, nobody gets in.",
            FIX,
        ),
        Some(_) => return (naming, None),
    };
    (naming, Some(note))
}

/// Metadata that somebody pasted or that is at an address, and which of the two they gave. Nothing is asked of an
/// address where there is a fault already.
pub async fn sent_metadata<S: Storage>(
    call: &mut Call<S>,
    fix: &'static str,
) -> Result<(&'static str, String), Problem> {
    let mut body = std::mem::take(&mut call.body);
    let has_either = body.has("text") != body.has("address");
    let sent = body.may("text", owned);
    let address = body.may("address", rules::web_address);
    if !has_either && !body.has_faults() {
        body.fault(
            "text",
            "Either the metadata has to be here, or the address where it is, and not both.",
            "Give \"text\", or \"address\" in its place.",
        );
    }
    body.done(Some(()))?;
    match (sent, address) {
        (Some(sent), _) => Ok(("text", sent)),
        (None, Some(address)) => {
            let read = call.saml.fetch(&address).await;
            let wrong = |why: String| Fault::new("address", Code::ValueWrong, why, fix);
            Ok(("address", read.map_err(wrong)?))
        }
        (None, None) => Err(Problem::failed(
            "neither the metadata nor its address was read",
        )),
    }
}

async fn metadata<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    const FIX: &str =
        "Open it yourself to see what is there. The app's id and its address can be typed too.";
    let (field, metadata) = sent_metadata(&mut call, FIX).await?;
    let said = call.saml.read(&metadata);
    let said = said.map_err(|why| Fault::new(field, Code::ValueWrong, why, FIX))?;
    let owner = call.by.organization();
    let same = call.storage.saml_apps_called(owner, &said.id).await;
    let same = same.map_err(failed)?.into_iter();
    let addresses = said.addresses.into_iter().map(|one| SamlAddressShown {
        address: one.address,
        number: one.number,
    });
    let mut name_formats: Vec<_> = Vec::new();
    for one in &said.names {
        if !name_formats.contains(&one.as_str()) {
            name_formats.push(one.as_str());
        }
    }
    let (naming, note) = as_it_asks(&said.names);
    Ok(Answer::of(&MetadataShown {
        name_formats,
        naming,
        notes: note.into_iter().collect(),
        addresses: addresses.collect(),
        certificates: said.certificates.into_iter().map(Into::into).collect(),
        signs_requests: said.signs,
        same_id: same.map(|one| Short::of(one.app, AppId::as_uuid)).collect(),
        id: said.id,
    }))
}

/// Somebody who was given an id of their own at an app.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlPersonId)]
pub struct PersonIdShown {
    person: Who,
    /// What the app is told that they are called.
    #[schema(example = "robin-7")]
    id_there: String,
}

impl From<SamlPersonId> for PersonIdShown {
    fn from(one: SamlPersonId) -> Self {
        Self {
            person: Who::of(one.member, MembershipId::as_uuid),
            id_there: one.id,
        }
    }
}

/// An id to give to somebody at an app.
#[derive(ToSchema)]
#[schema(example = json!({ "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e", "id_there": "robin-7" }))]
#[allow(dead_code, reason = "it describes what `set_person_id` reads")]
pub struct PersonIdToSet {
    /// Their id here, from the list of people.
    person: Uuid,
    /// The one by which the app knows them already.
    #[schema(max_length = 256)]
    id_there: String,
    /// Everybody who had the id before, by their ids here. An answer that refuses it for this names them.
    #[schema(max_items = 100, nullable = false)]
    was: Option<Vec<Uuid>>,
    /// What becomes of the id where somebody else has it at another account of the service, which is an app here with
    /// the same id: `kept`, and both have it, each at their own, or `given_up`, and they have it there no more. An
    /// answer that refuses it for this names them. If the two are one account, two who keep it are one person there.
    #[schema(nullable = false, pattern = "^(kept|given_up)$")]
    at_other_accounts: Option<String>,
}

fn a_person(value: &Value) -> Read<MembershipId> {
    an_id(value, MembershipId::from_uuid, "the list of people")
}

async fn person_ids<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = call.reference("app", AppId::from_uuid, Thing::App)?;
    let page = page(&mut call.query, MembershipId::from_uuid);
    std::mem::take(&mut call.query).done(Some(()))?;
    let ids = call.storage.saml_person_ids(&call.by, &wanted, page).await;
    let ids = List::of(
        ids.map_err(failed)?,
        |one| one.member.id.as_uuid(),
        PersonIdShown::from,
    );
    Ok(Answer::of(&ids))
}

async fn set_person_id<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = call.reference("app", AppId::from_uuid, Thing::App)?;
    let mut body = std::mem::take(&mut call.body);
    let person = body.need(
        "person",
        "the id of somebody in the list of people",
        a_person,
    );
    let id = body.need("id_there", "\"robin-7\"", owned);
    let was = body.may("was", |value| {
        each(value, MOST, "Give an id that fewer had.", a_person)
    });
    let there = body.may("at_other_accounts", |value| {
        word(value, &SamlNameThere::ALL, SamlNameThere::as_str)
    });
    let (person, id) = body.done(person.zip(id))?;
    if !call.saml.is_person_id(&id) {
        return Err(SamlFailure::PersonIdUnfit.into());
    }
    let was = was.unwrap_or_default();
    let shown = who(&call, person).await?;
    let set = call
        .storage
        .set_saml_person_id(&call.by, &wanted, person, Some(&id), &was, there);
    set.await.map_err(failed)?;
    Ok(Answer::of(&PersonIdShown {
        person: shown,
        id_there: id,
    }))
}

async fn end_person_id<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let wanted = call.reference("app", AppId::from_uuid, Thing::App)?;
    let person = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let shown = who(&call, person).await?;
    let ended = call
        .storage
        .set_saml_person_id(&call.by, &wanted, person, None, &[], None);
    ended.await.map_err(failed)?;
    Ok(Answer::of(&shown))
}

async fn who<S: Storage>(call: &Call<S>, person: MembershipId) -> Result<Who, Problem> {
    let person = call.storage.person(&call.by, person).await;
    let person = person.map_err(failed)?;
    Ok(Who {
        id: person.id.as_uuid(),
        name: person.name,
    })
}

impl From<SamlFailure> for Problem {
    fn from(why: SamlFailure) -> Self {
        match why {
            SamlFailure::AnotherWay => Self::new(
                Code::AppNotSaml,
                "This app does not sign people in with SAML.",
                "Read the app to see how it does. To connect it with SAML, add it again under another short name, with \"saml\".",
            ),
            SamlFailure::AddressTaken => Self::new(
                Code::SamlAddressTaken,
                "Another app with the same id has one of these addresses, or this one has it twice. A request could not be told to be of one of them.",
                "Give each address once, to the one app that takes answers there.",
            ),
            SamlFailure::PersonIdTaken => Self::new(
                Code::SamlPersonIdTaken,
                "Somebody else is called this at the app, or something that an app can take for the same. They would be one person there.",
                "\"hallkeep saml people\" lists who has an id of their own at this app. Take it from them first if it is not theirs. If nobody has it there, it is somebody's address: they are called so where they have no id of their own.",
            ),
            SamlFailure::PersonIdWas(one) => {
                let was = one.was.iter().map(|was| was.id.to_string());
                let was = was.collect::<Vec<_>>().join(", ");
                let mut whose = whose_it_was(
                    &quoted(&one.app.title),
                    one.member,
                    &one.was,
                    &one.there,
                    |was| quoted(&was.name),
                );
                let mut again = format!(
                    "Make sure that this is what you want. Then send it again with everybody who had it in `was`: {was}."
                );
                if !one.there.is_empty() {
                    let there =
                        who_has_it_there(&quoted(&one.id), &one.there, |who| quoted(&who.name));
                    whose = format!("{whose} {there} {ONE_ACCOUNT}")
                        .trim_start()
                        .to_owned();
                    again.push_str(" Say with it what becomes of the id there: \"at_other_accounts\": \"kept\" when both are to have it, each at their own account, and \"at_other_accounts\": \"given_up\" when it is to be theirs no more.");
                }
                Self::new(Code::SamlPersonIdWasTaken, whose, again)
            }
            SamlFailure::PersonIdElsewhere => Self::new(
                Code::SamlPersonIdElsewhere,
                "This id is in use at this app by somebody whom you cannot see, so it cannot be given to anybody here. Whoever has it is that person to the app.",
                "Give them another id. Whether this one is given up is for the admins of the organization that the other person belongs to.",
            ),
            SamlFailure::IdFixed => Self::new(
                Code::SamlIdFixed,
                "This app has people with an id of their own, or was said to be another account at its service. That was said of the app with this id, and would be wrong for another one.",
                "Take those ids from the people first. If it was said to be another account, or if there are too many ids, remove the app and add it again with the other id.",
            ),
            SamlFailure::PersonIdUnfit => Self::new(
                Code::SamlPersonIdUnfit,
                "Nobody can be called this. An id has up to 256 letters, and none that cannot be seen.",
                "Copy the id from the app again, without what stands around it.",
            ),
        }
    }
}

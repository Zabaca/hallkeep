//! What the target in `fuzz/` calls: an app that answers with anything at all, with what has to hold
//! whatever that is. It panics when it does not.

use std::cell::Cell;
use std::collections::HashSet;
use std::future::Future;
use std::pin::pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

use hallkeep_core::provisioning::{EverybodyStorage, Somebody};
use hallkeep_core::{AppId, MembershipId, OrganizationId, Outage, Storage, is_unseen};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::matching::{self, Whose};
use crate::{
    AccountId, Answer, App, AppAccount, By, Changes, Closing, Everybody, ExternalIds, Fault,
    FindsByAddress, Listing, Method, NotSent, Person, Preview, Profile, Request, Sends, Should,
    Step, Token, Unclear, Ways,
};

const TOKEN: &str = "the-token-of-this-app";
/// The person who is asked about, whose id an answer can have.
pub const PERSON: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0001);
pub const ADDRESS: &str = "robin@example.com";

/// Answers each request with the next piece, again from the first when there are no more.
struct Anything<'a> {
    pieces: Vec<&'a [u8]>,
    asked: Mutex<usize>,
}

impl Sends for Anything<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let Ok(mut asked) = self.asked.lock() else {
            return Err(NotSent::NoAnswer);
        };
        let shown = format!("{request:?}");
        assert!(!shown.contains(TOKEN) && !shown.contains('@'), "{shown}");
        assert_eq!(request.address.host_str(), Some("wiki.example.com"));
        let path = request.address.path();
        let below = path.strip_prefix("/scim/Users");
        let below = below.map(|rest| rest.strip_prefix('/').unwrap_or(rest));
        assert!(below.is_some_and(|id| !id.contains('/')), "{path}");
        let has_none = matches!(request.method, Method::Get | Method::Delete);
        assert_eq!(has_none, request.body.is_none());
        let piece = self.pieces.get(*asked % self.pieces.len().max(1));
        *asked += 1;
        assert!(*asked < 100_000, "it asks without an end");
        // The first byte says which number it comes with.
        let (first, body) = piece
            .and_then(|piece| piece.split_first())
            .unwrap_or((&0, &[]));
        let status = match first {
            b'{' | b'[' | b'"' | b' ' => 200,
            byte => 100 + 2 * u16::from(*byte),
        };
        Ok(Answer {
            status,
            retry_after: None,
            body: if status == 200 {
                piece.map(|piece| piece.to_vec()).unwrap_or_default()
            } else {
                body.to_vec()
            },
        })
    }
}

/// Runs what never waits, since nothing here does.
fn done<T>(work: impl Future<Output = T>) -> Option<T> {
    let mut context = Context::from_waker(Waker::noop());
    match pin!(work).poll(&mut context) {
        Poll::Ready(done) => Some(done),
        Poll::Pending => None,
    }
}

fn is_fit(account: &AppAccount) {
    let id = account.id.as_str();
    assert!(AccountId::try_from(id.to_owned()).is_ok(), "{id:?}");
    let shown = [&account.external_id, &account.name];
    let shown = shown
        .into_iter()
        .chain([&account.given_name, &account.family_name]);
    let shown = shown.flatten().chain(&account.addresses);
    for text in shown.chain([&account.user_name]) {
        assert!(text.chars().count() <= 310);
        let is_seen = |letter: char| letter == ' ' || !letter.is_control() && !is_unseen(letter);
        assert!(text.chars().all(is_seen), "{text:?}");
        assert!(!text.contains(TOKEN));
    }
}

/// Whether every account of a preview is in one place, and none that is not known in a step.
fn is_told_once(preview: &Preview) {
    let steps = preview.steps.iter().filter_map(|(_, step)| step.account());
    let mut ids = HashSet::new();
    for account in steps.chain(&preview.not_known) {
        is_fit(account);
        assert!(ids.insert(account.id.clone()), "{:?}", account.id);
    }
}

/// Kinds of apps that are asked differently, or believed differently.
fn ways() -> [Ways; 5] {
    let usual = Ways::default();
    [
        usual.clone(),
        Ways {
            changes: Changes::Put,
            finds_by_address: FindsByAddress::Never,
            ..usual.clone()
        },
        Ways {
            external_ids: ExternalIds::KeptAsMade,
            keeps_user_name: false,
            finds_by_external_id: false,
            finds_by_address: FindsByAddress::Email,
            ..usual.clone()
        },
        Ways {
            external_ids: ExternalIds::NotKept,
            changes: Changes::PatchTogether,
            ..usual.clone()
        },
        Ways {
            closed_holds_address: false,
            plain_json: true,
            ..usual
        },
    ]
}

/// An app whose answers are these bytes, taken apart at each NUL.
pub fn answers(sent: &[u8]) {
    // Another way with each length, since all of them for each would take too long.
    let ways = ways().into_iter().cycle().nth(sent.len() % 5);
    let ways = ways.unwrap_or_default();
    let app = |closing| {
        let token = Token::new(TOKEN)?;
        let ways = ways.clone();
        App::new(
            "https://wiki.example.com/scim/",
            token,
            ways,
            closing,
            sent.len() % 2 == 1,
        )
    };
    let apps = [app(Closing::Deactivate), app(Closing::Delete)];
    let has = Should::Have(Profile {
        address: ADDRESS.to_owned(),
        user_name: None,
        name: "Robin Vega".to_owned(),
        given_name: None,
        family_name: None,
    });
    for app in apps {
        let app = app.unwrap_or_else(|fault: Fault| unfit(fault));
        for should in [has.clone(), Should::HaveNone] {
            let sends = Anything {
                pieces: sent.split(|byte| *byte == 0).collect(),
                asked: Mutex::new(0),
            };
            let is_over = Cell::new(false);
            let work = held(&app, &sends, should, &is_over);
            assert!(done(work).is_some() && is_over.get());
        }
    }
}

#[expect(clippy::panic, reason = "it is made of what stands above")]
fn unfit(fault: Fault) -> App {
    panic!("{fault}")
}

/// An organization with nobody else in it.
struct Alone;

#[derive(Debug, thiserror::Error)]
#[error("nothing is asked that could go wrong")]
struct Never;

impl Storage for Alone {
    type Error = Never;

    fn outage(_: &Never) -> Option<Outage> {
        None
    }
}

impl EverybodyStorage for Alone {
    async fn everybody_rows(&self, _: OrganizationId, _: AppId) -> Result<Vec<Somebody>, Never> {
        Ok(Vec::new())
    }
}

async fn held(app: &App, sends: &Anything<'_>, should: Should, is_over: &Cell<bool>) {
    let now = OffsetDateTime::UNIX_EPOCH;
    let mut person = Person {
        id: MembershipId::from_uuid(PERSON),
        account: None,
        known_as: vec![ADDRESS.to_owned()],
        other_id: None,
        not_theirs: Vec::new(),
        turned_off: None,
        should,
    };
    let Ok(everybody) = Everybody::read(&Alone, OrganizationId::new(), AppId::new()).await else {
        return;
    };
    let mut listing = Listing::new();
    let mut steps = Vec::new();
    if app.read_on(sends, &mut listing, now).await.is_ok() {
        let known = std::slice::from_ref(&person);
        let _ = app.ask_for(sends, known, &mut listing, now).await;
        let preview = app.preview(std::slice::from_ref(&person), &everybody, &listing);
        assert!(preview.is_some());
        if let Some(preview) = preview {
            is_told_once(&preview);
            steps.extend(preview.steps.into_iter().map(|(_, step)| step));
        }
    } else {
        assert!(
            app.preview(std::slice::from_ref(&person), &everybody, &listing)
                .is_none()
        );
    }
    steps.extend(app.look_up(sends, &person, &everybody, now).await);
    for step in steps {
        // What a person's yes leads to is ours afterwards, whatever the app answered.
        if let Step::Unclear(Unclear::AnotherId(seen)) = &step
            && let Ok(after) = app.take_over(sends, &person, seen, &everybody, now).await
        {
            is_fit(&after);
            let whose = matching::whose(&person, &after, app.ways());
            assert_eq!(whose, Whose::Theirs(By::ExternalId));
        }
        if let Some(account) = step.account() {
            is_fit(account);
            // Nobody else's account is ever closed.
            let whose = matching::whose(&person, account, app.ways());
            assert!(matches!(whose, Whose::Theirs(_)));
            if app.ways().external_ids != ExternalIds::NotKept {
                let is_ours = |id: &String| matching::is_ours(id, &person);
                assert!(account.external_id.as_ref().is_none_or(is_ours));
            }
            person.account = Some(account.id.clone());
        }
        if let Ok(taken) = app.take(sends, &person, &step, now).await
            && let Some(after) = taken.account
        {
            is_fit(&after);
            // One that was made is known by our id, where the app keeps it.
            let is_kept = app.ways().external_ids != ExternalIds::NotKept;
            let has_ours = after.external_id.as_ref();
            let has_ours = has_ours.is_some_and(|id| matching::is_ours(id, &person));
            assert!(has_ours || !is_kept || !matches!(step, Step::Make(_)));
        }
    }
    is_over.set(true);
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::sample::Index;

    use super::*;

    const ACCOUNT: &str = r#"{"schemas":["urn:ietf:params:scim:schemas:core:2.0:User"],"id":"a1","externalId":"01900000-0000-7000-8000-000000000001","userName":"robin@example.com","name":{"formatted":"Robin Vega","givenName":"Robin","familyName":"Vega"},"displayName":"Robin","emails":[{"value":"robin@example.com","type":"work","primary":true}],"active":true}"#;

    fn list() -> String {
        format!(r#"{{"totalResults":2,"Resources":[{ACCOUNT},{{"id":"b","active":"False"}}]}}"#)
    }

    /// What takes the place of a few letters.
    fn put_in() -> impl Strategy<Value = String> {
        let parts = vec![
            "",
            "\"",
            "{",
            "}",
            "[",
            "]",
            ",",
            ":",
            "null",
            "true",
            "false",
            "\"false\"",
            "0",
            "-1",
            "1e999",
            "99999999999999999999",
            "\\u0000",
            "\\u202e",
            "\\ud800",
            "\0",
            "\0\u{c8}",
            "..",
            "/",
            "%2e",
            "id",
            "ID",
            "active",
            TOKEN,
            ADDRESS,
        ];
        prop_oneof![
            prop::sample::select(parts).prop_map(str::to_owned),
            any::<String>()
        ]
    }

    #[test]
    fn what_is_altered_here_is_taken_as_it_is() {
        let list = list();
        let pieces = vec![list.as_bytes()];
        let sends = Anything {
            pieces,
            asked: Mutex::new(0),
        };
        let token = Token::new(TOKEN).unwrap();
        let at = "https://wiki.example.com/scim/";
        let app = App::new(at, token, Ways::default(), Closing::Deactivate, false).unwrap();
        let mut listing = Listing::new();
        let read = app.read_on(&sends, &mut listing, OffsetDateTime::UNIX_EPOCH);
        assert_eq!(done(read), Some(Ok(())));
        assert!(listing.is_whole());
        let person = Person {
            id: MembershipId::from_uuid(PERSON),
            account: None,
            known_as: Vec::new(),
            other_id: None,
            not_theirs: Vec::new(),
            turned_off: None,
            should: Should::HaveNone,
        };
        let nobody = done(Everybody::read(&Alone, OrganizationId::new(), AppId::new()));
        let preview = app
            .preview(&[person], &nobody.unwrap().unwrap(), &listing)
            .unwrap();
        assert!(matches!(preview.steps[0].1, Step::Close { .. }));
        assert_eq!(preview.not_known.len(), 1);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5000))]

        #[test]
        fn an_altered_answer_is_read_or_refused(
            changes in prop::collection::vec((any::<Index>(), 0..12_usize, put_in()), 0..5),
            times in 1..4_usize,
        ) {
            let sent = vec![format!("{}\0{ACCOUNT}", list()); times].join("\0");
            let mut letters: Vec<char> = sent.chars().collect();
            for (at, length, put_in) in changes {
                let from = at.index(letters.len().max(1)).min(letters.len());
                let to = (from + length).min(letters.len());
                letters.splice(from..to, put_in.chars());
            }
            answers(letters.into_iter().collect::<String>().as_bytes());
        }

        #[test]
        fn whatever_bytes_are_answered_are_read_or_refused(sent in any::<Vec<u8>>()) {
            answers(&sent);
        }
    }
}

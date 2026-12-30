//! Somebody new who comes by an organization's outside login, as rows (ticket 44, part 3, refusal R60).
//!
//! What the other server says of an address is looked at by nothing here. Somebody is known by the account, by the
//! invitation whose link they hold, or by an address that they have shown by digits of ours.

use hallkeep_core::{
    Actor, Connected, Event, JoinedAs, JoinsBy, LetsIn, MayJoin, MeansVersion, MembershipId,
    Method, Named, NewByAccount, Opens, OrganizationId, OutsideAccount, OutsideLogin, OutsideNew,
    PersonId, ShownCode, SignUpRules, StaysOut, UnknownAccount, shown_fingerprint,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::customers::ByAddress;
use crate::error::{Error, Result, Taken};
use crate::invitations::{Brings, Used};
use crate::scope::{InOrganization, System, Tx};
use crate::sessions::hold;
use crate::sign_ups::{SHOWN_LASTS, rules_in};

/// Whom an account and what came beside it bring here.
struct Brought {
    /// The title of the login.
    login: String,
    address: String,
    /// It went there in a letter of ours, and what was in it came back.
    has_shown: bool,
    invited: Option<Used>,
    /// Whose the account is from before, and their place here.
    back: Option<(PersonId, MembershipId)>,
}

impl OutsideNew for Store {
    async fn digits_to_join_were_right(
        &self,
        unknown: &UnknownAccount,
        code: ShownCode,
        now: OffsetDateTime,
    ) -> Result<Option<bool>> {
        self.system(System::SignIn, |mut tx| async move {
            let is_first = sqlx::query_scalar(
                "UPDATE email_codes SET shown_until = coalesce(shown_until, $5)
                WHERE id = $1 AND browser_hash = $2 AND purpose = 'join' AND account_id = $3
                    AND used_at IS NULL AND expires_at > $4
                RETURNING shown_until = $5",
            )
            .bind(code.id)
            .bind(code.browser.as_slice())
            .bind(unknown.id)
            .bind(now)
            .bind(now + SHOWN_LASTS)
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, is_first))
        })
        .await
    }

    async fn may_join_by_account(
        &self,
        unknown: &UnknownAccount,
        account: &OutsideAccount,
        by: JoinsBy,
        now: OffsetDateTime,
    ) -> Result<MayJoin> {
        let here = unknown.login.organization();
        let may = self.in_organization(here, |tx| async move {
            let (mut tx, brought) = tx.brought_by_account(unknown, account, by, now).await?;
            let may = match brought {
                Ok(brought) => MayJoin::Yes {
                    is_back: brought.back.is_some(),
                    address: brought.address,
                    invited: match &brought.invited {
                        Some(used) => Some(tx.invited_there(used).await?),
                        None => None,
                    },
                },
                Err(why) => MayJoin::No(why),
            };
            Ok((tx, may))
        });
        match may.await {
            Err(Error::Ended) => Ok(MayJoin::No(StaysOut::Over)),
            may => may,
        }
    }

    async fn join_by_account(
        &self,
        unknown: &UnknownAccount,
        new: &NewByAccount<'_>,
        now: OffsetDateTime,
    ) -> Result<std::result::Result<JoinedAs, StaysOut>> {
        let here = unknown.login.organization();
        let turn = self.turn_to_sign_up(here).await?;
        let joined = self.change_in(here, None, |mut tx| async move {
            // Whoever ends a membership here, an invitation or the login waits, or was before this.
            tx.hold().await?;
            let (tx, joined) = tx.joins_by_account(unknown, new, now).await?;
            let is_in = joined.is_ok();
            Ok((if is_in { tx.anywhere() } else { tx.give_up() }, joined))
        });
        let joined = joined.await;
        turn.done();
        match joined {
            // Somebody else has shown at the same moment that it is theirs.
            Err(Error::Taken(Taken::Address)) => Ok(Err(StaysOut::IsKnown)),
            Err(Error::Ended) => Ok(Err(StaysOut::Over)),
            joined => joined,
        }
    }
}

impl Tx<InOrganization> {
    /// Looks at all that lets somebody new in, and changes nothing. Of an address that was not shown it says only what
    /// the link of an invitation says too.
    async fn brought_by_account(
        mut self,
        unknown: &UnknownAccount,
        account: &OutsideAccount,
        by: JoinsBy,
        now: OffsetDateTime,
    ) -> Result<(Self, std::result::Result<Brought, StaysOut>)> {
        let here = OrganizationId::from_uuid(self.organization());
        let login: Option<(Called, String)> = sqlx::query_as(
            "SELECT l.title::text, l.lets_in FROM outside_logins l
            WHERE l.organization_id = $1 AND l.id = $2
                AND outside_login_stands(l.id, $3, l.organization_id)",
        )
        .bind(self.organization())
        .bind(unknown.login.id.as_uuid())
        .bind(unknown.login.edition)
        .fetch_optional(self.connection())
        .await?;
        let Some((Called(login), lets_in)) = login else {
            return Ok((self, Err(StaysOut::Over)));
        };
        // Else they would belong here and get in nowhere: they have nothing but the account.
        let rules = self.rules(None).await?.rules;
        let is_open = LetsIn::from_name(&lets_in) == Some(LetsIn::Everybody);
        if !rules.methods.contains(&Method::OutsideLogin)
            || !(is_open || matches!(by, JoinsBy::Link { .. }))
        {
            return Ok((self, Err(StaysOut::NotOpen)));
        }
        let (link, code) = match by {
            JoinsBy::Link { link, shown } => (Some(link), shown),
            JoinsBy::Digits(shown) => (None, Some(shown)),
        };
        let mut waiting = self.enter(System::SignIn).await?;
        let waits: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM outside_begun WHERE id = $1 AND what = 'unknown'
                AND browser_hash = $2 AND edition = $3 AND expires_at > $4)",
        )
        .bind(unknown.id)
        .bind(unknown.browser.as_slice())
        .bind(unknown.login.edition)
        .bind(now)
        .fetch_one(waiting.connection())
        .await?;
        let shown = match code {
            None => None,
            Some(code) => {
                sqlx::query_scalar::<_, String>(
                    "SELECT address::text FROM email_codes
                    WHERE id = $1 AND browser_hash = $2 AND purpose = 'join' AND account_id = $3
                        AND used_at IS NULL AND shown_until > $4",
                )
                .bind(code.id)
                .bind(code.browser.as_slice())
                .bind(unknown.id)
                .bind(now)
                .fetch_optional(waiting.connection())
                .await?
            }
        };
        if !waits || (code.is_some() && shown.is_none()) {
            let why = match waits {
                true => StaysOut::NotShown,
                false => StaysOut::Over,
            };
            return Ok((waiting.in_organization(here).await?, Err(why)));
        }
        let (mut tx, whose) = waiting.whose_account(here, account).await?;
        let mut left = None;
        if let Some(whose) = whose {
            // Also where the login was removed and made again, and whatever address they have there now.
            left = match tx.place_of(whose).await? {
                Some((_, None)) => return Ok((tx, Err(StaysOut::IsKnown))),
                Some((place, Some(ended_at))) if link.is_some() => Some((whose, place, ended_at)),
                _ => return Ok((tx, Err(StaysOut::HasLeft))),
            };
        }
        let Some(link) = link else {
            let address = shown.unwrap_or_default();
            let (tx, brought) = tx.brought_by(&address, None, now).await?;
            let invited = match brought {
                ByAddress::Known => return Ok((tx, Err(StaysOut::IsKnown))),
                ByAddress::WasThere => return Ok((tx, Err(StaysOut::WasThere))),
                ByAddress::Invited(used) => Some(used),
                ByAddress::Nobody => None,
            };
            let mut tx = tx;
            if invited.is_none() {
                let rules = tx.signs_up_here().await?;
                if !rules.iter().all(|rules| rules.takes(&address)) {
                    return Ok((tx, Err(StaysOut::WrongDomain)));
                }
                // Where the domain is what lets somebody in, as when they sign up to the app.
                if rules.iter().any(|rules| !rules.domains.is_empty())
                    && tx.ended_with_the_mailbox(&address).await?
                {
                    return Ok((tx, Err(StaysOut::WasThere)));
                }
            }
            let brought = Brought {
                login,
                address,
                has_shown: true,
                invited,
                back: None,
            };
            return Ok((tx, Ok(brought)));
        };
        let (tx, found) = tx.invited(&link).await?;
        let found = found.filter(|(_, expires_at)| now < *expires_at);
        let Some((used, _)) = found else {
            return Ok((tx, Err(StaysOut::LinkOver)));
        };
        let is_of_it = |shown: &String| shown.eq_ignore_ascii_case(&used.address);
        if !shown.as_ref().is_none_or(is_of_it) {
            return Ok((tx, Err(StaysOut::NotShown)));
        }
        let (mut tx, mut back) = (tx, None);
        if let Some((person, place, ended_at)) = left {
            if !used.brings_back(ended_at) {
                return Ok((tx, Err(StaysOut::LinkOver)));
            }
            let may;
            (tx, may) = tx
                .may_come_back(person, unknown.login, account, &used.address)
                .await?;
            if !may {
                return Ok((tx, Err(StaysOut::HasLeft)));
            }
            back = Some((person, place));
        } else {
            let takes;
            (tx, takes) = tx.takes_in_new(&used).await?;
            if !takes {
                return Ok((tx, Err(StaysOut::LinkOver)));
            }
        }
        let brought = Brought {
            login,
            address: used.address.clone(),
            has_shown: used.by_mail || shown.is_some(),
            invited: Some(used),
            back,
        };
        Ok((tx, Ok(brought)))
    }

    /// Whether this account alone brings back whose it is. It is their only way in, and they belong nowhere else, so
    /// nothing is left to ask them about and whoever runs the login gets nothing of another organization. And the
    /// address that was invited is theirs, not somebody else's by now.
    async fn may_come_back(
        self,
        person: PersonId,
        login: OutsideLogin,
        account: &OutsideAccount,
        address: &str,
    ) -> Result<(Self, bool)> {
        let here = login.organization();
        let mut finding = self.enter(System::FindPerson).await?;
        let holder = finding.person_at(address).await?;
        let mut own = finding.as_person(person).await?;
        let stands: Option<bool> = sqlx::query_scalar(
            "SELECT p.disabled_at IS NULL
                AND EXISTS (SELECT FROM person_emails e WHERE e.person_id = p.id
                    AND e.address_key = lower($2 COLLATE \"C\") AND e.given_up_at IS NULL
                    AND (e.given OR e.verified_at IS NOT NULL))
                AND EXISTS (SELECT FROM outside_people o WHERE o.person_id = p.id
                    AND o.organization_id = $3 AND o.login_id = $4 AND o.issuer = $5 AND o.subject = $6)
            FROM people p WHERE p.id = $1",
        )
        .bind(own.person())
        .bind(address)
        .bind(here.as_uuid())
        .bind(login.id.as_uuid())
        .bind(&account.issuer)
        .bind(&account.subject)
        .fetch_optional(own.connection())
        .await?;
        let belongs_nowhere = own.belongs_to().await?.is_empty();
        let opens = own.ways_in().await?.besides(&[], address);
        // The account itself is one of them.
        let has_only_this = matches!(&opens[..], [Opens::Account(_)]);
        let may = stands == Some(true)
            && belongs_nowhere
            && has_only_this
            && holder.is_none_or(|holder| holder == person);
        Ok((own.in_organization(here).await?, may))
    }

    async fn joins_by_account(
        self,
        unknown: &UnknownAccount,
        new: &NewByAccount<'_>,
        now: OffsetDateTime,
    ) -> Result<(Self, std::result::Result<JoinedAs, StaysOut>)> {
        let here = OrganizationId::from_uuid(self.organization());
        let finding = self.enter(System::SignIn).await?;
        let (mut tx, whose) = finding.whose_account(here, new.account).await?;
        if let Some(whose) = whose {
            // Whoever gives them something, takes something away or disables them waits, or was before this.
            let mut own = tx.as_person(whose).await?;
            hold(whose).fetch_optional(own.connection()).await?;
            tx = own.in_organization(here).await?;
        }
        let judged = tx.brought_by_account(unknown, new.account, new.by, now);
        let (tx, brought) = judged.await?;
        let brought = match brought {
            Ok(brought) => brought,
            Err(why) => return Ok((tx, Err(why))),
        };
        // Whoever connects the account meanwhile holds no lock of the organization: one of the two finds it. The digits
        // go with it.
        let mut waiting = tx.enter(System::SignIn).await?;
        let taken = sqlx::query("DELETE FROM outside_begun WHERE id = $1 AND what = 'unknown'")
            .bind(unknown.id)
            .execute(waiting.connection())
            .await?;
        let tx = waiting.in_organization(here).await?;
        if taken.rows_affected() == 0 {
            return Ok((tx, Err(StaysOut::Over)));
        }
        if let (Some((person, place)), Some(used)) = (brought.back, &brought.invited) {
            let back = tx.comes_back(person, place, used, new.parts.clone(), now);
            let (tx, version) = back.await?;
            return Ok((tx, Ok(JoinedAs { person, version })));
        }
        let brings = Brings {
            person: new.person,
            name: &new.name,
            parts: &new.parts,
            means: None,
            address: &brought.address,
            has_shown_address: brought.has_shown,
        };
        let (tx, member) = tx.new_person(&brings, now).await?;
        let Some(member) = member else {
            return Ok((tx, Err(StaysOut::IsKnown)));
        };
        let mut own = tx.as_person(new.person).await?;
        let connected = own.connect(unknown.login, new.account, new.their_address, now);
        let why_not = match connected.await? {
            Connected::Done => None,
            Connected::SomebodyElses => Some(StaysOut::IsKnown),
            _ => Some(StaysOut::Over),
        };
        let mut tx = own.in_organization(here).await?;
        if let Some(why_not) = why_not {
            return Ok((tx, Err(why_not)));
        }
        let login = Named {
            id: unknown.login.id,
            name: brought.login,
        };
        let actor = Actor::Person(member.id);
        match &brought.invited {
            Some(used) => {
                tx.use_up(used, member, now).await?;
            }
            None => {
                // Also where no app here has whoever signs up wait: of several the strictest counts.
                tx.came_by_themselves(member.id).await?;
                let login = login.clone();
                tx.record(actor, &Event::JoinedByOutsideLogin { member, login })
                    .await?;
            }
        }
        let address = new.their_address.map(str::to_owned);
        let event = Event::OutsideLoginConnected {
            login,
            address,
            certificate: new.account.signed_by.map(|one| shown_fingerprint(&one)),
        };
        tx.record(actor, &event).await?;
        // Nobody new has lost anything.
        let joined = JoinedAs {
            person: new.person,
            version: MeansVersion::default(),
        };
        Ok((tx, Ok(joined)))
    }

    /// What each app says that signs people up into this organization. Whoever comes by a login of it meets that
    /// app's domains too.
    async fn signs_up_here(&mut self) -> Result<Vec<SignUpRules>> {
        let rows =
            sqlx::query("SELECT domains, waits, own FROM sign_ups WHERE into_organization_id = $1")
                .bind(self.organization())
                .fetch_all(self.connection())
                .await?;
        rows.iter().map(rules_in).collect()
    }
}

impl Tx<System> {
    /// Whom an account was connected to here, also by a login that is gone and when they have taken it off. Also one by SAML with
    /// the same names: it is most likely the same server, and nobody comes in by what this finds.
    async fn whose_account(
        self,
        here: OrganizationId,
        account: &OutsideAccount,
    ) -> Result<(Tx<InOrganization>, Option<PersonId>)> {
        let mut tx = self.enter(System::FindPerson).await?;
        let whose: Option<Uuid> = sqlx::query_scalar(
            "SELECT person_id FROM outside_people
            WHERE organization_id = $1 AND issuer = $2 AND subject = $3",
        )
        .bind(here.as_uuid())
        .bind(&account.issuer)
        .bind(&account.subject)
        .fetch_optional(tx.connection())
        .await?;
        let tx = tx.in_organization(here).await?;
        Ok((tx, whose.map(PersonId::from_uuid)))
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    use hallkeep_core::{NotAllowed, OutsideLoginChange, OutsideLogins};
    let (store, side) = (walk.store, walk.side);
    let as_it_is = OutsideLoginChange::default();
    let changed = store.change_outside_login(walk.by, side.outside.id, None, &as_it_is);
    let stands_no_more = matches!(changed.await, Err(Error::NotAllowed(_)));
    let was = format!(
        "SELECT rules::text FROM organizations WHERE id = '{}'",
        side.organization
    );
    let was = walk.fixture.database.value(was).await;
    let login = tests::open(walk.fixture, side).await;
    let unknown = crate::outside_people::tests::came(store, login).await;
    let shown = tests::shows(walk.fixture, &unknown, "outside-new@example.com").await;
    // Whoever is new stands on what waits for them, so here that is what has ended.
    let ends =
        "UPDATE outside_begun SET expires_at = now() - interval '1 minute' WHERE what = 'unknown'";
    let ends = if stands_no_more { ends } else { "SELECT 1" };
    walk.prepare(ends.to_owned()).await;
    let done = tests::joins(store, &unknown, "outside-new", JoinsBy::Digits(shown)).await;
    let done = match done {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(StaysOut::Over)) => Err(Error::NotAllowed(NotAllowed::Permission)),
        Ok(Err(why)) => panic!("{why:?}"),
        Err(error) => Err(error),
    };
    walk.did("join_by_account", done).await;
    let as_before = format!(
        "UPDATE organizations SET rules = '{was}' WHERE id = '{}';
        UPDATE outside_logins SET disabled_at = now() WHERE id = '{}'",
        side.organization, side.outside.id
    );
    walk.prepare(as_before).await;
}

#[cfg(test)]
pub(crate) mod tests {
    use hallkeep_core::{
        Acting, CodeFor, Departures, Failure, Holder, Invitations, JobId, MailedCode, Management,
        Means, NameParts, NewInvitation, NewJob, Organizations, OutsideLogin, OutsideLoginFailure,
        OutsideLogins, OutsidePeople, Ref, Risk, Role, Sessions, Whose, Work,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use tokio::task::JoinSet;

    use super::*;
    use crate::approvals::waits;
    use crate::manage::tests::{inside, key_by};
    use crate::outside_people::tests::{account, came};
    use crate::testing::{Fixture, Side};

    /// Turns the login on for everybody who comes by it, and gives it as it is from then on.
    pub(crate) async fn open(fixture: &Fixture, side: &Side) -> OutsideLogin {
        let (of, id) = (side.organization, side.outside.id);
        let owns = format!(
            "organization_id = '{of}' AND membership_id = '{}' AND role_id = '{}'",
            side.member.membership, side.roles.owner
        );
        let ready = format!(
            "UPDATE outside_logins SET disabled_at = now(), client_id = 'hallkeep', lets_in = 'everybody',
                only_claim = 'hd', only_is = 'northwind.example' WHERE id = '{id}';
            INSERT INTO outside_secrets (organization_id, login_id, sealed) VALUES ('{of}', '{id}', 'sealed')
                ON CONFLICT DO NOTHING;
            UPDATE outside_logins SET tried_at = now() WHERE id = '{id}';
            UPDATE organizations SET rules = '{{\"methods\": [\"passkey\"], \"second_step\": false}}'
                WHERE id = '{of}';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                VALUES ('{of}', '{}', '{}') ON CONFLICT DO NOTHING",
            side.member.membership, side.roles.owner
        );
        fixture.database.run(ready).await;
        // By the way that the program has, so that nothing here rests on what it would refuse.
        let by = inside(&fixture.store, side, &side.member).await;
        let is = format!("SELECT version::text FROM outside_logins WHERE id = '{id}'");
        let is = fixture.database.value(is).await.parse().unwrap();
        let is = hallkeep_core::TurnOnOutside::at(is);
        let on = fixture.store.turn_on_outside_login(&by, id, &is).await;
        assert!(on.unwrap().on);
        let no_owner = format!("DELETE FROM membership_roles WHERE {owns}");
        fixture.database.run(no_owner).await;
        let edition = format!("SELECT edition FROM outside_editions WHERE login_id = '{id}'");
        let edition = fixture.database.value(edition).await;
        OutsideLogin::of(of, id, edition.parse().unwrap())
    }

    /// Has a letter sent, and types what it says.
    pub(crate) async fn shows(
        fixture: &Fixture,
        unknown: &UnknownAccount,
        address: &str,
    ) -> ShownCode {
        let (id, now) = (Uuid::now_v7(), OffsetDateTime::now_utc());
        let code = MailedCode {
            id,
            browser: unknown.browser,
            address: address.to_owned(),
            purpose: CodeFor::Join,
            person: None,
            app: None,
            account: Some(unknown.id),
            sealed: b"sealed".to_vec(),
        };
        let job = JobId::new();
        let job = NewJob {
            id: job,
            whose: Whose::Nobody,
            app: None,
            key: job.to_string(),
            work: Work::SendCode {
                code: id,
                signs_up: true,
            },
            sealed: None,
        };
        let store = &fixture.store;
        store.keep_code(&code, &job, None, now).await.unwrap();
        let shown = ShownCode {
            id,
            browser: unknown.browser,
        };
        let first = store.digits_to_join_were_right(unknown, shown, now).await;
        assert_eq!(first, Ok(Some(true)));
        shown
    }

    pub(crate) async fn joins(
        store: &Store,
        unknown: &UnknownAccount,
        subject: &str,
        by: JoinsBy,
    ) -> Result<std::result::Result<JoinedAs, StaysOut>> {
        let account = account(subject);
        let new = NewByAccount {
            person: PersonId::new(),
            name: "Kim".to_owned(),
            parts: NameParts::default(),
            account: &account,
            their_address: None,
            by,
        };
        let now = OffsetDateTime::now_utc();
        store.join_by_account(unknown, &new, now).await
    }

    /// Refusal R60: one account in many browsers, or many accounts with one address, all at once: one person joins,
    /// and what the others came with stays as it was.
    #[tokio::test]
    async fn of_many_at_once_one_joins() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let login = open(&fixture, &fixture.a).await;
        for same_account in [true, false] {
            let mut at_once = JoinSet::new();
            for n in 0..12_u8 {
                let mut unknown = came(store, login).await;
                // Each in a browser of its own.
                unknown.browser = [100 + n; 32];
                unknown.id = Uuid::now_v7();
                store
                    .keep_unknown_account(&unknown, None, OffsetDateTime::now_utc())
                    .await
                    .unwrap();
                let (subject, address) = match same_account {
                    true => ("one".to_owned(), format!("new-{n}@example.com")),
                    false => (format!("many-{n}"), "one@example.com".to_owned()),
                };
                let shown = shows(&fixture, &unknown, &address).await;
                let store = store.clone();
                at_once.spawn(async move {
                    joins(&store, &unknown, &subject, JoinsBy::Digits(shown)).await
                });
            }
            let done = at_once.join_all().await;
            let is_in = done.iter().filter(|done| matches!(done, Ok(Ok(_)))).count();
            let is_known = done
                .iter()
                .filter(|done| **done == Ok(Err(StaysOut::IsKnown)));
            assert_eq!((is_in, is_known.count()), (1, 11), "{done:?}");
        }
    }

    /// Refusal R60: turned off, changed or narrowed after the last page was opened, a login brings nobody in. The pages
    /// look at it before that, so here the store is asked by itself.
    #[tokio::test]
    async fn a_login_that_was_changed_meanwhile_brings_nobody_in() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        for (n, (change, expected)) in [
            ("disabled_at = now()", Err(StaysOut::Over)),
            ("client_id = 'another'", Err(StaysOut::Over)),
            ("only_is = 'another.example'", Err(StaysOut::Over)),
            // It is still the same login.
            ("title = 'People'", Ok(())),
        ]
        .into_iter()
        .enumerate()
        {
            let login = open(&fixture, &fixture.a).await;
            let unknown = came(store, login).await;
            let shown = shows(&fixture, &unknown, &format!("new-{n}@example.com")).await;
            let id = login.id;
            let change = format!("UPDATE outside_logins SET {change} WHERE id = '{id}'");
            fixture.database.run(change.clone()).await;
            let by = JoinsBy::Digits(shown);
            let done = joins(store, &unknown, "kims", by).await;
            assert_eq!(done.unwrap().map(drop), expected, "{change}");
        }
    }

    /// Refusal: whoever came uninvited gets into no app without a person's yes, whether or not an app here has those who
    /// sign up wait. Whoever is asked reads by which login they came.
    #[tokio::test]
    async fn whoever_came_uninvited_gets_an_app_only_by_a_persons_yes() {
        for waits_there in [false, true] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let signs_up = format!(
                "DELETE FROM sign_ups WHERE organization_id = '{0}';
                INSERT INTO sign_ups (organization_id, app_id, into_organization_id, on_since, waits)
                VALUES ('{0}', '{1}', '{0}', now(), {waits_there});
                UPDATE organizations SET agents_need_approval = true WHERE id = '{0}'",
                a.organization, a.app
            );
            fixture.database.run(signs_up).await;
            let login = open(&fixture, a).await;
            let unknown = came(store, login).await;
            let shown = shows(&fixture, &unknown, "kim@example.com").await;
            let done = joins(store, &unknown, "kims", JoinsBy::Digits(shown)).await;
            done.unwrap().unwrap();
            let kim = "SELECT id FROM memberships WHERE address = 'kim@example.com'";
            let kim = fixture.database.value(kim).await;
            let has = format!("SELECT count(*) FROM access WHERE membership_id = '{kim}'");
            assert_eq!(fixture.database.value(&has).await, "0");

            let by = Acting::operator(a.organization);
            let (agent, _) = key_by(store, &by, "robot", [21; 32]).await;
            let to = Holder::Person(MembershipId::from_uuid(kim.parse().unwrap()));
            let now = OffsetDateTime::now_utc();
            let app = Ref::Id(a.app);
            let given = store.grant(&agent, &app, &to, None, None, now).await;
            let asked = waits(given.map(drop));
            assert!(asked.risks.contains(&Risk::LetsInStranger));
            let came = asked.known.iter().find_map(|one| one.came.as_ref());
            let came = came.expect("how they came");
            assert!(came.is_stranger && came.shown);
            assert_eq!(came.by_login.as_deref(), Some("Google"));
            assert_eq!(fixture.database.value(&has).await, "0");
        }
    }

    /// Whatever role an invitation gives, somebody new can take it by a login, as they can come in by one with it. An
    /// owner who has nothing else is none who can still come in: the last way in of the others stays.
    #[tokio::test]
    async fn an_owner_who_has_only_the_login_does_not_count_as_one_who_can_come_in() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let of = a.organization;
        for role in ["member", "auditor", "helper", "admin", "owner"] {
            let login = open(&fixture, a).await;
            let link = *Uuid::now_v7().as_bytes();
            let link: [u8; 32] = [link, link].concat().try_into().unwrap();
            let hex = link.map(|byte| format!("{byte:02x}")).concat();
            let invite = format!(
                "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, by_mail, letter_id,
                    expires_at)
                SELECT gen_random_uuid(), '{of}', 'new-{role}@example.com', id, decode('{hex}', 'hex'), true,
                    gen_random_uuid(), now() + interval '1 day' FROM roles
                WHERE organization_id = '{of}' AND key = '{role}' AND app_id IS NULL"
            );
            fixture.database.run(invite).await;
            let unknown = came(store, login).await;
            let by = JoinsBy::Link { link, shown: None };
            let done = joins(store, &unknown, role, by).await;
            assert_eq!(done.unwrap().map(drop), Ok(()), "{role}");
            let has = format!(
                "SELECT coalesce(string_agg(r.key::text, ' '), 'none') FROM memberships m
                JOIN membership_roles h ON h.membership_id = m.id JOIN roles r ON r.id = h.role_id
                WHERE m.organization_id = '{of}' AND m.address = 'new-{role}@example.com'"
            );
            let gives = if role == "member" { "none" } else { role };
            assert_eq!(fixture.database.value(&has).await, gives);
        }
        // The new one is the only owner, and has been here for long.
        let alone = format!(
            "DELETE FROM membership_roles h USING roles r, memberships m
            WHERE r.id = h.role_id AND m.id = h.membership_id AND h.organization_id = '{of}'
                AND r.key = 'owner' AND m.address <> 'new-owner@example.com';
            UPDATE memberships SET created_at = now() - interval '30 days' WHERE organization_id = '{of}'"
        );
        fixture.database.run(alone).await;
        let by = Acting::operator(of);
        let now = OffsetDateTime::now_utc();
        let off = async || {
            let off = store.turn_off_outside_login(&by, a.outside.id, &[], now);
            off.await.map(|is| is.on)
        };
        let no_owner = Failure::OutsideLogin(OutsideLoginFailure::NoOwnerLeft);
        assert_eq!(off().await, Err(no_owner.into()));
        let passkey =
            "INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
            SELECT gen_random_uuid(), person_id, 'login.example.com', '\\x01', '{}', 'laptop'
            FROM memberships WHERE address = 'new-owner@example.com'";
        fixture.database.run(passkey).await;
        assert_eq!(off().await, Ok(false));
    }

    /// Refusal R60: digits alone bring nobody in by a login that lets in only who is here or invited.
    #[tokio::test]
    async fn digits_alone_count_where_everybody_is_let_in() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let login = open(&fixture, &fixture.a).await;
        let narrow = "UPDATE outside_logins SET lets_in = 'here_or_invited'";
        fixture.database.run(narrow).await;
        let edition = format!(
            "SELECT edition FROM outside_editions WHERE login_id = '{}'",
            login.id
        );
        let edition = fixture.database.value(edition).await;
        let login = OutsideLogin::of(login.organization(), login.id, edition.parse().unwrap());
        let unknown = came(store, login).await;
        let shown = shows(&fixture, &unknown, "kim@example.com").await;
        let done = joins(store, &unknown, "kims", JoinsBy::Digits(shown)).await;
        assert_eq!(done, Ok(Err(StaysOut::NotOpen)));
    }

    /// Refusal R60: a link counts while it works, digits beside it for the address that it was made for, and the address
    /// is marked as shown only when a letter has shown it.
    #[tokio::test]
    async fn a_link_counts_for_its_address_while_it_works() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let login = open(&fixture, &fixture.a).await;
        let over = Err(StaysOut::LinkOver);
        for (n, (works, by_mail, shows_address, expected, is_shown)) in [
            (false, true, None, over, false),
            (
                true,
                false,
                Some("another@example.com"),
                Err(StaysOut::NotShown),
                false,
            ),
            (true, false, None, Ok(()), false),
            (true, true, None, Ok(()), true),
            (true, false, Some("Invited-4@example.com"), Ok(()), true),
        ]
        .into_iter()
        .enumerate()
        {
            let link = [100 + u8::try_from(n).unwrap(); 32];
            let hex = link.map(|byte| format!("{byte:02x}")).concat();
            let address = format!("invited-{n}@example.com");
            let invite = format!(
                "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, by_mail, letter_id,
                    expires_at)
                VALUES (gen_random_uuid(), '{}', '{address}', '{}', decode('{hex}', 'hex'), {by_mail},
                    gen_random_uuid(), now() + interval '{} days')",
                fixture.a.organization,
                fixture.a.roles.member,
                if works { 1 } else { -1 },
            );
            fixture.database.run(invite).await;
            let unknown = came(store, login).await;
            let shown = match shows_address {
                Some(address) => Some(shows(&fixture, &unknown, address).await),
                None => None,
            };
            let by = JoinsBy::Link { link, shown };
            let done = joins(store, &unknown, &format!("kims-{n}"), by).await;
            assert_eq!(done.unwrap().map(drop), expected, "{n}");
            let is = format!(
                "SELECT count(*) FROM person_emails WHERE address = '{address}' AND verified_at IS NOT NULL"
            );
            let is = fixture.database.value(is).await;
            assert_eq!(is, u8::from(is_shown).to_string(), "{n}");
        }
    }

    /// Refusal R60: digits are right for the account that they were asked for with, and are never kept without one.
    #[tokio::test]
    async fn digits_belong_to_one_account() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let login = open(&fixture, &fixture.a).await;
        let unknown = came(store, login).await;
        let shown = shows(&fixture, &unknown, "kim@example.com").await;
        let now = OffsetDateTime::now_utc();
        let again = store.digits_to_join_were_right(&unknown, shown, now).await;
        assert_eq!(again, Ok(Some(false)));
        let mut other = unknown.clone();
        other.id = Uuid::now_v7();
        let wrong = store.digits_to_join_were_right(&other, shown, now).await;
        assert_eq!(wrong, Ok(None));
        let elsewhere = ShownCode {
            browser: [9; 32],
            ..shown
        };
        let wrong = store.digits_to_join_were_right(&unknown, elsewhere, now);
        assert_eq!(wrong.await, Ok(None));
        let late = now + time::Duration::minutes(11);
        let wrong = store.digits_to_join_were_right(&unknown, shown, late);
        assert_eq!(wrong.await, Ok(None));

        // Those of an account that waits in another browser, brought here with all that belongs to them.
        let mut theirs = unknown.clone();
        (theirs.id, theirs.browser) = (Uuid::now_v7(), [9; 32]);
        let kept = store.keep_unknown_account(&theirs, None, now).await;
        kept.unwrap();
        let brought = shows(&fixture, &theirs, "robin@example.com").await;
        for code in [elsewhere, brought] {
            let done = joins(store, &unknown, "kims", JoinsBy::Digits(code)).await;
            assert_eq!(done, Ok(Err(StaysOut::NotShown)));
        }
        let mut moved = unknown.clone();
        moved.browser = [9; 32];
        let done = joins(store, &moved, "kims", JoinsBy::Digits(shown)).await;
        assert_eq!(done, Ok(Err(StaysOut::Over)));
        let over = "UPDATE outside_begun SET expires_at = now() - interval '1 minute' WHERE what = 'unknown'";
        fixture.database.run(over).await;
        let done = joins(store, &unknown, "kims", JoinsBy::Digits(shown)).await;
        assert_eq!(done, Ok(Err(StaysOut::Over)));

        // Whoever comes again in this browser begins anew, and the digits went with what they came with.
        came(store, login).await;
        let left = "SELECT count(*) FROM email_codes WHERE account_id = ";
        let left = format!("{left}'{}'", unknown.id);
        assert_eq!(fixture.database.value(left).await, "0");
    }

    const KIMS: &str = "kim@example.com";

    /// Somebody who has nothing but an account, and was ended.
    struct Ended {
        fixture: Fixture,
        login: OutsideLogin,
        person: PersonId,
        place: MembershipId,
    }

    async fn ended() -> Ended {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let login = open(&fixture, a).await;
        let unknown = came(store, login).await;
        let shown = shows(&fixture, &unknown, KIMS).await;
        let done = joins(store, &unknown, "kims", JoinsBy::Digits(shown)).await;
        let person = done.unwrap().unwrap().person;
        let place = format!("SELECT id FROM memberships WHERE address = '{KIMS}'");
        let place = fixture.database.value(place).await.parse().unwrap();
        let place = MembershipId::from_uuid(place);
        let operator = Acting::operator(a.organization);
        let group = Ref::Id(a.group);
        store.add_to_group(&operator, &group, place).await.unwrap();
        let admin = store.give_role(&operator, place, Role::Admin).await;
        admin.unwrap();
        // Another one's, which they could have seen while they were an admin.
        invites(&fixture, "other@example.com", 1).await;
        let end = store.end_membership(&operator, place, OffsetDateTime::now_utc());
        end.await.unwrap();
        Ended {
            fixture,
            login,
            person,
            place,
        }
    }

    async fn invites(fixture: &Fixture, address: &str, link: u8) {
        let new = NewInvitation {
            role: Role::Helper,
            ..crate::invitations::tests::new(address, [link; 32])
        };
        let by = Acting::operator(fixture.a.organization);
        let made = fixture
            .store
            .invite(&by, &new, None, OffsetDateTime::now_utc());
        made.await.unwrap();
    }

    fn link(link: u8) -> JoinsBy {
        JoinsBy::Link {
            link: [link; 32],
            shown: None,
        }
    }

    /// With a link, in a browser of its own: as the page is asked first, and then by the button.
    async fn opens(
        ended: &Ended,
        subject: &str,
        by: JoinsBy,
    ) -> std::result::Result<JoinedAs, StaysOut> {
        let store = &ended.fixture.store;
        let unknown = came(store, ended.login).await;
        let now = OffsetDateTime::now_utc();
        let whose = account(subject);
        let may = store.may_join_by_account(&unknown, &whose, by, now);
        let may = may.await.unwrap();
        let done = joins(store, &unknown, subject, by).await.unwrap();
        match (&may, &done) {
            (MayJoin::Yes { is_back, .. }, Ok(joined)) => {
                assert_eq!(*is_back, joined.person == ended.person);
            }
            (MayJoin::No(why), Err(not)) => assert_eq!(why, not),
            _ => panic!("the page says {may:?}, and then {done:?}"),
        }
        done
    }

    /// Whoever is invited back comes in by the account that is all they have: the same person in the same place, with
    /// what the invitation says and nothing of what they had, and whoever else was signed in as them is out.
    #[tokio::test]
    async fn an_account_brings_back_whoever_is_invited_back() {
        let kim = ended().await;
        let (fixture, person) = (&kim.fixture, kim.person);
        let store = &fixture.store;
        let now = OffsetDateTime::now_utc();
        let by = hallkeep_core::SignedInBy::EmailCode;
        let other = store.start_session(person, by, [90; 32], now).await;
        other.unwrap().unwrap();
        invites(fixture, KIMS, 2).await;
        let joined = opens(&kim, "kims", link(2)).await.unwrap();
        assert_eq!(joined.person, person);
        let operator = Acting::operator(fixture.a.organization);
        let is = store.person(&operator, kim.place).await.unwrap();
        assert_eq!((is.ended_at, is.name.as_str()), (None, "Kim"));
        assert_eq!(is.roles, std::collections::BTreeSet::from([Role::Helper]));
        assert!(is.groups.is_empty(), "{:?}", is.groups);
        let open = format!(
            "SELECT count(*) FROM sessions WHERE person_id = '{}' AND revoked_at IS NULL",
            person.as_uuid()
        );
        assert_eq!(fixture.database.value(open).await, "0");
        // Their session begins with the number that they have now, and the account signs them in from then on.
        let by = hallkeep_core::SignedInBy::OutsideLogin(kim.login);
        let kims = account("kims");
        let known = store.person_of_account(kim.login, &kims, now);
        assert_eq!(known.await, Ok(Some((person, joined.version))));
        let shown = hallkeep_core::JustShown {
            version: joined.version,
            ..by.into()
        };
        let session = store.start_session(person, shown, [91; 32], now).await;
        session.unwrap().unwrap();
        assert_eq!(opens(&kim, "kims", link(2)).await, Err(StaysOut::IsKnown));
    }

    /// Refusal R60: nobody comes back by an account without an invitation that is for them, made since they left and
    /// open, nor where it is not all they have, or the address is somebody else's by now. They stay ended, and the
    /// invitation stays as it was.
    #[tokio::test]
    async fn an_account_brings_nobody_back_but_whoever_is_invited_back() {
        let id = Uuid::now_v7();
        let has_left = StaysOut::HasLeft;
        for (what, change, expected) in [
            ("nothing", "SELECT 1", None),
            (
                "taken back",
                "UPDATE invitations SET revoked_at = now()",
                Some(StaysOut::LinkOver),
            ),
            (
                "over",
                "UPDATE invitations SET expires_at = now() - interval '1 minute'",
                Some(StaysOut::LinkOver),
            ),
            (
                "used",
                "UPDATE invitations SET used_at = now()",
                Some(StaysOut::LinkOver),
            ),
            (
                "made before",
                "UPDATE invitations SET created_at = now() - interval '1 day'",
                Some(StaysOut::LinkOver),
            ),
            (
                "another one's",
                "UPDATE invitations SET address = 'robin@example.com'",
                Some(has_left),
            ),
            (
                "another one's, and theirs was never shown",
                "UPDATE invitations SET address = 'robin@example.com' WHERE address = 'kim@example.com';
                UPDATE person_emails SET verified_at = NULL WHERE person_id = '$KIM'",
                Some(has_left),
            ),
            (
                "disabled",
                "UPDATE people SET disabled_at = now() WHERE id = '$KIM'",
                Some(has_left),
            ),
            (
                "taken off",
                "UPDATE outside_people SET login_id = NULL",
                Some(has_left),
            ),
            (
                "another account",
                "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
                SELECT '$ID', organization_id, person_id, login_id, issuer, 'another', now() FROM outside_people WHERE person_id = '$KIM'",
                Some(has_left),
            ),
            (
                "taken off, and another account",
                "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
                SELECT '$ID', organization_id, person_id, login_id, issuer, 'another', now() FROM outside_people WHERE person_id = '$KIM';
                UPDATE outside_people SET login_id = NULL WHERE subject = 'kims'",
                Some(has_left),
            ),
            (
                "another way in",
                "INSERT INTO passwords (person_id, hash) VALUES ('$KIM', '$argon2id$')",
                Some(has_left),
            ),
            (
                "another address",
                "INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES ('$ID', '$KIM', 'kim@another.example', now())",
                Some(has_left),
            ),
            (
                "given up",
                "UPDATE person_emails SET verified_at = NULL, given_up_at = now() WHERE person_id = '$KIM'",
                Some(has_left),
            ),
            (
                "somebody else's",
                "UPDATE person_emails SET verified_at = NULL WHERE person_id = '$KIM';
                INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES ('$ID', '$OTHER', 'KIM@example.com', now())",
                Some(has_left),
            ),
            (
                "elsewhere",
                "INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES ('$ID', '$B', '$KIM', 'Kim', 'kim@example.com')",
                Some(has_left),
            ),
        ] {
            let kim = ended().await;
            let fixture = &kim.fixture;
            invites(fixture, KIMS, 2).await;
            let change = change
                .replace("$KIM", &kim.person.as_uuid().to_string())
                .replace("$OTHER", &fixture.a.member.person.as_uuid().to_string())
                .replace("$B", &fixture.b.organization.to_string())
                .replace("$ID", &id.to_string());
            fixture.database.run(change).await;
            let rows = format!(
                "SELECT (SELECT m::text FROM memberships m WHERE id = '{}')
                    || (SELECT string_agg(i::text, ' ' ORDER BY id) FROM invitations i)
                    || (SELECT string_agg(p::text, ' ' ORDER BY id) FROM people p)",
                kim.place
            );
            let before = fixture.database.value(&rows).await;
            // The one from before they left is somebody else's, and was open all the time.
            let first = opens(&kim, "kims", link(1)).await;
            assert_eq!(first, Err(StaysOut::LinkOver), "{what}");
            // By digits there is no way back, also where an invitation waits.
            let unknown = came(&fixture.store, kim.login).await;
            let shown = shows(fixture, &unknown, KIMS).await;
            let done = joins(&fixture.store, &unknown, "kims", JoinsBy::Digits(shown)).await;
            assert_eq!(done, Ok(Err(has_left)), "{what}");
            let done = opens(&kim, "kims", link(2)).await;
            if let Some(expected) = expected {
                assert_eq!(done, Err(expected), "{what}");
                assert_eq!(fixture.database.value(&rows).await, before, "{what}");
            } else {
                assert_eq!(done.map(|joined| joined.person), Ok(kim.person));
            }
        }
    }

    /// Refusal R60: whoever is given another way in at that very moment does not come back by the account alone.
    #[tokio::test]
    async fn what_somebody_gets_meanwhile_counts_as_they_come_back() {
        let kim = ended().await;
        let (fixture, person) = (&kim.fixture, kim.person.as_uuid());
        invites(fixture, KIMS, 2).await;
        let unknown = came(&fixture.store, kim.login).await;
        let mut other = fixture.database.superuser().await;
        let gets = format!(
            "BEGIN; SELECT FROM people WHERE id = '{person}' FOR UPDATE;
            INSERT INTO passwords (person_id, hash) VALUES ('{person}', '$argon2id$')"
        );
        other.execute(AssertSqlSafe(gets)).await.unwrap();
        let store = fixture.store.clone();
        let done = tokio::spawn(async move { joins(&store, &unknown, "kims", link(2)).await });
        fixture.database.until_one_waits().await;
        other.execute("COMMIT").await.unwrap();
        assert_eq!(done.await.unwrap(), Ok(Err(StaysOut::HasLeft)));
    }

    /// Refusal R60: of many who open one invitation at once, by the account of whoever left and by others, one is let in.
    #[tokio::test]
    async fn of_many_who_come_back_at_once_one_does() {
        for others in [false, true] {
            let kim = ended().await;
            let store = &kim.fixture.store;
            invites(&kim.fixture, KIMS, 2).await;
            let mut at_once = JoinSet::new();
            for n in 0..10_u8 {
                let mut unknown = came(store, kim.login).await;
                unknown.browser = [100 + n; 32];
                unknown.id = Uuid::now_v7();
                let kept = store.keep_unknown_account(&unknown, None, OffsetDateTime::now_utc());
                kept.await.unwrap();
                let store = store.clone();
                let subject = match others && n % 2 == 0 {
                    true => format!("other-{n}"),
                    false => "kims".to_owned(),
                };
                at_once.spawn(async move { joins(&store, &unknown, &subject, link(2)).await });
            }
            let done = at_once.join_all().await;
            let is_in = done.iter().filter(|done| matches!(done, Ok(Ok(_))));
            assert_eq!(is_in.count(), 1, "{done:?}");
            assert!(done.iter().all(Result::is_ok), "{done:?}");
        }
    }

    /// Refusals R58 and R60: what an admin took away is not an app's to give back. Its key is asked by an address, and
    /// Kim left with another one, which the key is not told. Its invitation brings Kim back by the account no more than
    /// by any other way.
    #[tokio::test]
    async fn an_invitation_of_an_apps_key_brings_nobody_back_by_an_account() {
        use hallkeep_core::{Customers, InvitesToApp, MemberChange, NewLink, decide_for_customer};

        let fixture = Fixture::create().await;
        let (store, a, b, now) = (
            &fixture.store,
            &fixture.a,
            &fixture.b,
            OffsetDateTime::now_utc(),
        );
        let login = open(&fixture, a).await;
        let unknown = came(store, login).await;
        let shown = shows(&fixture, &unknown, KIMS).await;
        let done = joins(store, &unknown, "kims", JoinsBy::Digits(shown)).await;
        let person = done.unwrap().unwrap().person;
        let place = format!("SELECT id FROM memberships WHERE address = '{KIMS}'");
        let place = fixture.database.value(place).await.parse().unwrap();
        let place = MembershipId::from_uuid(place);
        // The first organization was made for an app of the second.
        let made_for = format!(
            "SET session_replication_role = replica;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title, made_for_app,
                served_name, served_title)
            VALUES ('{}', '{}', '{}', 'B', true, 'a', 'A')",
            b.organization, b.app, a.organization
        );
        fixture.database.run(made_for).await;
        let owner = Acting::operator(b.organization);
        crate::customers::tests::key(store, &owner, Role::Admin, Some(&[b.app]), 9).await;

        let admin = Acting::operator(a.organization);
        let renamed = MemberChange {
            address: Some("kim.lind@example.com".to_owned()),
            ..MemberChange::default()
        };
        let renamed = store.change_person(&admin, place, None, &renamed).await;
        renamed.unwrap();
        store.end_membership(&admin, place, now).await.unwrap();

        let key = decide_for_customer(store, [9; 32], b.app, a.organization, now).await;
        let key = key.unwrap().unwrap();
        let new = InvitesToApp {
            address: KIMS.to_owned(),
            address_mark: [1; 32],
            role: None,
            link: NewLink {
                hash: [81; 32],
                letter: None,
                handed: false,
            },
        };
        let invited = store.invite_to_app(&key, &new, OffsetDateTime::now_utc());
        invited.await.unwrap();
        let kim = Ended {
            fixture,
            login,
            person,
            place,
        };
        for stays_elsewhere in [false, true] {
            if stays_elsewhere {
                let elsewhere = format!(
                    "INSERT INTO memberships (id, organization_id, person_id, name, address)
                    SELECT gen_random_uuid(), '{}', person_id, name, address FROM memberships WHERE id = '{}'",
                    kim.fixture.b.organization,
                    place.as_uuid()
                );
                kim.fixture.database.run(elsewhere).await;
            }
            for account in ["kims", "one that nobody has"] {
                let done = opens(&kim, account, link(81)).await;
                assert_eq!(done, Err(StaysOut::LinkOver), "{account} {stays_elsewhere}");
            }
        }
        let is_out = format!(
            "SELECT ended_at IS NOT NULL FROM memberships WHERE id = '{}'",
            place.as_uuid()
        );
        assert_eq!(kim.fixture.database.value(is_out).await, "true");
    }

    /// Refusal R60: digits from an address that somebody had here before they were ended bring in nobody new either.
    #[tokio::test]
    async fn an_address_that_somebody_had_before_they_were_ended_brings_nobody_in() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let login = open(&fixture, a).await;
        let place = a.member.membership;
        for address in ["kim@example.com", "kim.lind@example.com"] {
            let becomes =
                format!("UPDATE memberships SET address = '{address}' WHERE id = '{place}'");
            fixture.database.run(becomes).await;
        }
        let by = Acting::operator(a.organization);
        let ended = store.end_membership(&by, place, OffsetDateTime::now_utc());
        ended.await.unwrap();
        let unknown = came(store, login).await;
        let shown = shows(&fixture, &unknown, "Kim@example.com").await;
        let done = joins(store, &unknown, "kims", JoinsBy::Digits(shown)).await;
        assert_eq!(done, Ok(Err(StaysOut::WasThere)));
    }

    /// Refusals R60 and R73: where certain domains are taken, whoever was ended brings nobody new in with something
    /// behind a `+`.
    #[tokio::test]
    async fn whoever_was_ended_comes_by_no_login_with_a_plus_where_certain_domains_are_taken() {
        for certain in [true, false] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let login = open(&fixture, a).await;
            if certain {
                let takes = "UPDATE sign_ups SET domains = '{example.com}'".to_owned();
                fixture.database.run(takes).await;
            }
            let place = a.member.membership;
            let becomes =
                format!("UPDATE memberships SET address = 'kim@example.com' WHERE id = '{place}'");
            fixture.database.run(becomes).await;
            let by = Acting::operator(a.organization);
            let ended = store.end_membership(&by, place, OffsetDateTime::now_utc());
            ended.await.unwrap();

            let unknown = came(store, login).await;
            let shown = shows(&fixture, &unknown, "kim+x@example.com").await;
            let done = joins(store, &unknown, "another", JoinsBy::Digits(shown)).await;
            match certain {
                true => assert_eq!(done, Ok(Err(StaysOut::WasThere))),
                false => assert!(matches!(done, Ok(Ok(_))), "{done:?}"),
            }
            // Whoever was never there, and whoever is there still with something behind a `+`.
            for (n, address) in ["noa@example.com", "noa+x@example.com"].iter().enumerate() {
                let mut unknown = came(store, login).await;
                unknown.browser = [50 + u8::try_from(n).unwrap(); 32];
                unknown.id = Uuid::now_v7();
                let kept = store.keep_unknown_account(&unknown, None, OffsetDateTime::now_utc());
                kept.await.unwrap();
                let shown = shows(&fixture, &unknown, address).await;
                let done = joins(store, &unknown, address, JoinsBy::Digits(shown)).await;
                assert!(matches!(done, Ok(Ok(_))), "{address}: {done:?}");
            }
        }
    }
}

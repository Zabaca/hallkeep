//! Whose accounts in an app wait for a person by name, and the yes to them (ticket 33).
//!
//! As with a whole preview, a yes does nothing in the app: it is kept beside the person, and whoever settles the
//! account does by it what was read, or asks anew.

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::provisioning::{
    AGREED_FOR, ANSWERED_AT_ONCE, AccountShown, AccountThere, AsksPeople, NotTheirs,
    ProvisioningFailure, Read, State, StillUsed, Waiting, YesTo, points_to,
};
use hallkeep_core::{
    Acting, Actor, AppId, Event, MembershipId, Named, NotAllowed, Permission, Ref, Role,
};
use serde::Deserialize;
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::{Called, if_name_in, name_in};
use crate::error::{Error, Result};
use crate::manage::each;
use crate::provisioning::names_there;
use crate::scope::{InOrganization, Tx};
use crate::settling::{known_account, waits_about};

/// Everybody here whom this part of some JSON names, by their name.
macro_rules! named_in {
    ($path:literal) => {
        concat!(
            "(SELECT coalesce(jsonb_agg(jsonb_build_array(b.id, b.name) ORDER BY b.name, b.id), '[]') FROM memberships b
        WHERE b.organization_id = $1 AND b.id IN (SELECT (one #>> '{}')::uuid
            FROM jsonb_path_query(",
            $path,
            ") one))"
        )
    };
}
pub(crate) use named_in;

/// The same as they are read.
pub(crate) fn named(row: &PgRow, column: &str) -> Result<Vec<Named<MembershipId>>> {
    let Json(all): Json<Vec<(Uuid, Called)>> = row.try_get(column)?;
    let named = |(id, Called(name))| Named {
        id: MembershipId::from_uuid(id),
        name,
    };
    Ok(all.into_iter().map(named).collect())
}

/// The account in the step at this place of `waits`, as `Step::asks_about` of the crate `scim` finds it.
macro_rules! account_of {
    ($step:literal) => {
        concat!(
            "waits #> '{",
            $step,
            ",matched,account}', waits #> '{",
            $step,
            ",change,account}', waits #> '{",
            $step,
            ",close,account}', waits #> '{",
            $step,
            ",unclear,another_id}', waits #> '{",
            $step,
            ",unclear,no_longer_fits}', waits #> '{",
            $step,
            ",unclear,somebody_elses,account}', waits #> '{",
            $step,
            ",unclear,several_people,account}'"
        )
    };
}

/// Whether somebody works with the account that is to be deleted, and is asked whether it is theirs. That is answered first.
macro_rules! is_asked_of_another {
    () => {
        "(jsonb_path_exists(waits, '$.**.close.how ? (@ == \"delete\")')
            AND EXISTS (SELECT FROM app_accounts g WHERE g.organization_id = $1 AND g.app_id = $2
                AND g.membership_id <> k.membership_id AND g.seen ->> 'should' = 'have'
                -- Who may not be told of is asked nothing, though their line keeps what was asked before.
                AND NOT g.waits ? 'not_told'
                AND jsonb_path_exists(g.waits, '$.**.id ? (@ == $ids[*])', jsonb_build_object('ids',
                    jsonb_path_query_array(k.waits, '$.**.close.account.id')))))"
    };
}

/// What a yes to somebody's question means, whether it names somebody else, and which one it is. How `Waits` of the
/// crate `scim` is written, which this reads. Of somebody who should have no account, one with an id from elsewhere is
/// closed by hand in the app. A deletion that the app refused, or did not do for a day, is asked about as before.
macro_rules! question {
    () => {
        concat!(
            "CASE
        WHEN waits -> 'step' ?| ARRAY['matched', 'change'] THEN 'theirs'
        WHEN ",
            is_asked_of_another!(),
            " THEN NULL
        WHEN coalesce(waits #>> '{step,close,how}', waits #>> '{refused,step,close,how}',
            waits #>> '{given_up,step,close,how}') = 'delete' THEN 'delete'
        WHEN waits #> '{step,close}' IS NOT NULL THEN 'turn_off'
        WHEN seen ->> 'should' IS DISTINCT FROM 'have' THEN NULL
        WHEN waits #> '{step,unclear,another_id}' IS NOT NULL
            THEN CASE WHEN o.id IS NULL OR o.ended_at IS NOT NULL THEN 'take_over' END
        WHEN o.id IS NOT NULL THEN 'hand_over'
    END AS answer,
    ",
            is_asked_of_another!(),
            " AS comes_after,
    o.id IS NOT NULL OR jsonb_path_exists(waits, '$.**.strange[*].of[*]') AS is_alone,
    coalesce(seen ->> 'should' = 'have_none', false) AS is_out,
    o.id AS had_id, o.name::text AS had_by,
    ",
            named_in!("waits, '$.**.strange[*].of[*].member'"),
            " AS beside,
    nullif(coalesce(",
            account_of!("step"),
            ", ",
            account_of!("refused,step"),
            ", ",
            account_of!("given_up,step"),
            ", waits -> 'may_be_there'), 'null') AS account,
    ARRAY(SELECT DISTINCT one #>> '{}' FROM jsonb_path_query(waits, '$.**.strange[*].address') one ORDER BY 1) AS strange,
    sha256(convert_to(waits::text, 'UTF8')) AS read"
        )
    };
}

/// Whether somebody had said of an account in this person's question that it is not theirs.
macro_rules! is_denied {
    () => {
        "jsonb_path_exists(k.waits, '$.**.id ? (@ == $ids[*])', jsonb_build_object('ids',
            jsonb_path_query_array(k.not_theirs, '$[*].id'))) AS is_denied"
    };
}

/// Our id for somebody, where the account at this place of `waits` has one, and no id from elsewhere.
macro_rules! id_of_ours {
    ($account:literal) => {
        concat!(
            "CASE WHEN k.waits #>> '{",
            $account,
            ",external_id}' ~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
                THEN (k.waits #>> '{",
            $account,
            ",external_id}')::uuid END"
        )
    };
}

/// Whose they are, with the one other person here who has the account that a question is about, or who had it: an id of
/// somebody who has left is no id from elsewhere. Where it would be two, nobody can say it here. Two whom the
/// organization shows with one address are told apart by no account, so that is put right here first.
macro_rules! whose {
    () => {
        concat!(
            "FROM app_accounts k
        JOIN memberships m ON m.organization_id = $1 AND m.id = k.membership_id
        LEFT JOIN memberships o ON o.organization_id = $1
            AND o.id = coalesce((k.waits #>> '{step,unclear,somebody_elses,who,member}')::uuid,
                CASE WHEN jsonb_array_length(k.waits #> '{step,unclear,several_people,who}') = 1
                    AND k.waits #> '{step,unclear,several_people,account}' <> 'null'
                    AND NOT EXISTS (SELECT FROM memberships l WHERE l.organization_id = $1 AND l.id <> m.id
                        AND l.id::text <> k.waits #>> '{step,unclear,several_people,who,0,member}'
                        AND l.id = ",
            id_of_ours!("step,unclear,several_people,account"),
            ")
                    THEN (k.waits #>> '{step,unclear,several_people,who,0,member}')::uuid END,
                ",
            id_of_ours!("step,unclear,another_id"),
            ")
            AND (o.ended_at IS NOT NULL OR o.address IS DISTINCT FROM m.address)
        WHERE k.organization_id = $1 AND k.app_id = $2 AND k.waits IS NOT NULL
            AND k.seen ->> 'should' IS DISTINCT FROM 'stays'
            -- Somebody has said by name that it is another person's now, so nobody is asked about it for this one.
            AND NOT EXISTS (SELECT FROM app_accounts g WHERE g.organization_id = $1 AND g.app_id = $2
                AND g.membership_id <> k.membership_id AND g.waits #> '{agreed,step,unclear}' IS NOT NULL
                AND (g.waits #>> '{agreed,until}')::bigint > extract(epoch FROM now())
                AND jsonb_path_exists(k.waits, '$.**.id ? (@ == $ids[*])', jsonb_build_object('ids',
                    jsonb_path_query_array(g.waits, '$.**.id'))))"
        )
    };
}

struct Question {
    answer: Option<YesTo>,
    is_alone: bool,
    had_by: Option<Named<MembershipId>>,
    beside: Vec<Named<MembershipId>>,
    read: Read,
}

impl Question {
    /// Everybody whose role a yes has to reach, as [`Event::changes_people`] has it of the answer.
    fn names(&self, member: MembershipId) -> Vec<MembershipId> {
        let others = self.had_by.iter().chain(&self.beside);
        others.map(|one| one.id).chain([member]).collect()
    }
}

fn whose(row: &PgRow) -> Result<MembershipId> {
    Ok(MembershipId::from_uuid(row.try_get("membership_id")?))
}

fn question(row: &PgRow) -> Result<Question> {
    let answer: Option<&str> = row.try_get("answer")?;
    let read: Vec<u8> = row.try_get("read")?;
    let read = read.try_into().map_err(|_| Error::Refused {
        state: "read".to_owned(),
    })?;
    let had: Option<Uuid> = row.try_get("had_id")?;
    Ok(Question {
        answer: answer.and_then(YesTo::from_word),
        is_alone: row.try_get("is_alone")?,
        had_by: had.zip(if_name_in(row, "had_by")?).map(|(id, name)| Named {
            id: MembershipId::from_uuid(id),
            name,
        }),
        beside: named(row, "beside")?,
        read: Read(read),
    })
}

impl Tx<InOrganization> {
    /// Whoever says yes has read that somebody had said before that it is not theirs, so that is over.
    async fn keep_yeses(
        &mut self,
        app: AppId,
        whom: &[(MembershipId, Read)],
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE app_accounts SET wanted = wanted + 1, waits_since = $4,
                not_theirs = jsonb_path_query_array(not_theirs, '$[*] ? (!(@.id == $ids[*]))',
                    jsonb_build_object('ids', jsonb_path_query_array(waits, '$.**.id'))),
                waits = jsonb_build_object('agreed', jsonb_build_object(
                    'step', coalesce(waits -> 'step', waits #> '{refused,step}', waits #> '{given_up,step}'),
                    'until', $5::bigint))
            WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY ($3)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(each(whom, |(id, _)| id.as_uuid()))
        .bind(now)
        .bind((now + AGREED_FOR).unix_timestamp())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The account that this person's question is about is known as theirs no more, and what points to them in it now says
    /// nothing from now on. Whose it was stays known, so that they are named when it goes to somebody else.
    async fn keep_that_it_is_not_theirs(
        &mut self,
        app: AppId,
        member: MembershipId,
        shown: &AccountShown,
    ) -> Result<()> {
        let row = sqlx::query(concat!(
            "WITH ",
            names_there!(),
            " SELECT k.membership_id, k.account_id, k.other_id, k.not_theirs,
                k.known_as || ARRAY[m.address::text, coalesce(n.name_there, '')] AS known_as,
                (SELECT one #>> '{}' FROM jsonb_path_query_first(k.waits, '$.**.external_id') one) AS external_id
            FROM app_accounts k JOIN memberships m ON m.organization_id = $1 AND m.id = k.membership_id
            LEFT JOIN names n ON n.membership_id = m.id
            WHERE k.organization_id = $1 AND k.app_id = $2 AND k.membership_id = $3"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let known = known_account(&row, member)?;
        let external_id: Option<String> = row.try_get("external_id")?;
        let there = shown.addresses.iter().chain([&shown.user_name]);
        let own = known.known_as.iter().map(String::as_str);
        let pointed = points_to(
            member,
            own,
            external_id.as_deref(),
            there.map(String::as_str),
        );
        let id = shown.id.clone();
        let not_theirs = NotTheirs { id, pointed }.with(known.not_theirs);
        sqlx::query(
            "INSERT INTO accounts_once_known (organization_id, app_id, account_id, membership_id)
            SELECT organization_id, app_id, account_id, membership_id FROM app_accounts
            WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3 AND account_id = $4
            ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .bind(&shown.id)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "UPDATE app_accounts SET wanted = wanted + 1, waits = NULL, waits_since = NULL, not_theirs = $5,
                account_id = nullif(account_id, $4),
                other_id = CASE WHEN account_id IS DISTINCT FROM $4 THEN other_id END,
                made_id = nullif(made_id, $4), made_at = CASE WHEN made_id IS DISTINCT FROM $4 THEN made_at END
            WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .bind(&shown.id)
        .bind(Json(not_theirs))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whether somebody still uses the account that each of these questions is about. Those who can open the app here get what
    /// is theirs, so of whoever is asked about it is asked only when they are to have none.
    ///
    /// Everybody whom the questions name is asked about at once, each once.
    async fn ask_which_are_still_used(
        self,
        app: AppId,
        rows: &[PgRow],
        asked: &[Question],
    ) -> Result<(Self, Vec<StillUsed>)> {
        let mut named = Vec::with_capacity(rows.len());
        for (row, asked) in rows.iter().zip(asked) {
            let own = whose(row)?;
            let is_out: bool = row.try_get("is_out")?;
            let mut names = asked.names(own);
            names.retain(|one| is_out || *one != own);
            named.push(names);
        }
        let all: BTreeSet<_> = named.iter().flatten().copied().collect();
        let all = Vec::from_iter(all);
        let (mut tx, have) = self.who_has_without(app, &all).await?;
        let have: HashMap<_, _> = have.into_iter().collect();
        let mut still_used = Vec::with_capacity(rows.len());
        for (row, names) in rows.iter().zip(&named) {
            let of_members = names.iter().filter_map(|one| have.get(one)).max();
            let of_members = of_members.copied().unwrap_or(StillUsed::No);
            let account = row.try_get::<Option<Json<Account>>, _>("account")?;
            let account = account.map(|Json(one)| one);
            let names = account.iter().flat_map(|one| one.addresses.iter());
            let names = names.chain(account.iter().map(|one| &one.user_name));
            let addresses: Vec<_> = names.cloned().collect();
            let there = AccountThere {
                id: account.as_ref().map(|one| one.id.as_str()),
                addresses: &addresses,
            };
            let own = whose(row)?;
            let (back, is_used) = tx
                .or_used_by_an_address(app, own, of_members, &there)
                .await?;
            tx = back;
            still_used.push(is_used);
        }
        Ok((tx, still_used))
    }
}

#[derive(Deserialize)]
struct Account {
    id: String,
    name: Option<String>,
    #[serde(default)]
    user_name: String,
    #[serde(default)]
    addresses: Vec<String>,
}

/// The account that it is about, for whoever says yes to it. `Waits` of the crate `scim` has it so.
fn account(row: &PgRow, member: MembershipId) -> Result<AccountShown> {
    let Json(Account {
        id,
        name,
        user_name,
        addresses,
        ..
    }) = row.try_get("account")?;
    Ok(AccountShown {
        member,
        id,
        name,
        user_name,
        addresses,
        strange: row.try_get("strange")?,
    })
}

/// What somebody has said of these questions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Said {
    Yes,
    /// That the account is not this person's.
    No,
}

impl AsksPeople for Store {
    async fn accounts_that_wait(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        after: Option<(OffsetDateTime, MembershipId)>,
        limit: u16,
    ) -> Result<Vec<Waiting>> {
        let is_agent = matches!(by.actor(), Actor::Agent(_));
        self.read(by, |mut tx| async move {
            let app = tx.own_app(app).await?.id;
            let rows = sqlx::query(concat!(
                "SELECT k.membership_id, m.name::text AS name, m.address::text AS address, k.waits_since, ",
                question!(),
                ", ",
                named_in!("waits, '$.**.member'"),
                " AS others, ",
                is_denied!(),
                ",
                    CASE WHEN NOT $3 THEN k.waits::text END AS waits ",
                whose!(),
                "                     AND NOT k.waits ? 'agreed'
                    AND ($4::timestamptz IS NULL OR (k.waits_since, k.membership_id) > ($4, $5))
                ORDER BY k.waits_since, k.membership_id LIMIT $6"
            ))
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(is_agent)
            .bind(after.map(|(since, _)| since))
            .bind(after.map(|(_, id)| id.as_uuid()))
            .bind(i64::from(limit))
            .fetch_all(tx.connection())
            .await?;
            let ids: Vec<Uuid> = rows
                .iter()
                .map(|row| row.try_get("membership_id"))
                .collect::<Result<_, _>>()?;
            let mut lost = tx.what_took(app, &ids).await?;
            let questions = rows.iter().map(question).collect::<Result<Vec<_>>>()?;
            let (mut tx, still_used) = tx.ask_which_are_still_used(app, &rows, &questions).await?;
            let names = rows.iter().zip(&questions);
            let names = names.map(|(row, one)| Ok(one.names(whose(row)?)));
            let names = names.collect::<Result<Vec<_>>>()?;
            let roles = tx.highest_of_each(&names.concat()).await?;
            let mut all = Vec::with_capacity(rows.len());
            let each = rows.iter().zip(questions).zip(names).zip(still_used);
            for (((row, question), names), is_used) in each {
                let names_one = row
                    .try_get::<Option<Json<Account>>, _>("account")?
                    .is_some();
                let highest = names.iter().filter_map(|id| roles.get(id)).max();
                let highest = highest.copied().unwrap_or(Role::Member);
                let can = |role: &Role| role.may(Permission::ManageApps) && role.reaches(highest);
                let member = Named {
                    id: whose(row)?,
                    name: name_in(row, "name")?,
                };
                let mut others = named(row, "others")?;
                others.retain(|one| *one != member && Some(one) != question.had_by.as_ref());
                all.push(Waiting {
                    names_one,
                    used: Some(is_used).filter(|used| *used != StillUsed::No || names_one),
                    member,
                    address: row.try_get("address")?,
                    since: row.try_get("waits_since")?,
                    answer: question.answer,
                    comes_after: row.try_get("comes_after")?,
                    is_alone: question.is_alone,
                    is_denied: row.try_get("is_denied")?,
                    needs: Role::ALL.into_iter().find(can).unwrap_or(Role::Owner),
                    had_by: question.had_by,
                    lost: lost.remove(&row.try_get("membership_id")?),
                    others,
                    read: question.read,
                    waits: row.try_get("waits")?,
                });
            }
            Ok((tx, all))
        })
        .await
    }

    async fn agree_to_accounts(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        whom: &[(MembershipId, Read)],
        now: OffsetDateTime,
    ) -> Result<()> {
        self.answer(by, app, whom, Said::Yes, now).await
    }

    async fn say_not_theirs(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        whom: (MembershipId, Read),
        now: OffsetDateTime,
    ) -> Result<()> {
        self.answer(by, app, &[whom], Said::No, now).await
    }
}

impl Store {
    async fn answer(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        whom: &[(MembershipId, Read)],
        said: Said,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.change(by, Permission::ManageApps, |mut tx, own| async move {
            let app = tx.hold_app(app).await?;
            tx.hold_connection(app).await?;
            let is = tx.provisioned(app).await?;
            let is = is.ok_or(ProvisioningFailure::NotConnected)?;
            match is.state {
                State::On => {}
                State::Stopped(why) => return Err(ProvisioningFailure::HasStopped(why).into()),
                State::SettingUp | State::NewToken => {
                    return Err(ProvisioningFailure::QuestionOld.into());
                }
            }
            if whom.len() > ANSWERED_AT_ONCE {
                return Err(ProvisioningFailure::OneByOne.into());
            }
            // All that is changed here is held at once, in the order in which everybody does.
            let ids: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT jsonb_path_query(waits, '$.**.id') #>> '{}' FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY ($3)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(each(whom, |(id, _)| id.as_uuid()))
            .fetch_all(tx.connection())
            .await?;
            let held: Vec<Uuid> = sqlx::query_scalar(concat!(
                "SELECT membership_id FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2
                    AND (membership_id = ANY ($3) OR account_id = ANY ($4) OR ",
                waits_about!("$4"),
                ") ORDER BY membership_id FOR NO KEY UPDATE"
            ))
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(each(whom, |(id, _)| id.as_uuid()))
            .bind(&ids)
            .fetch_all(tx.connection())
            .await?;
            let rows = sqlx::query(concat!(
                "SELECT k.membership_id, m.name::text AS name, ",
                is_denied!(),
                ", ",
                question!(),
                " ",
                whose!(),
                " AND k.membership_id = ANY ($3)
                ORDER BY k.membership_id FOR NO KEY UPDATE OF k"
            ))
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(each(whom, |(id, _)| id.as_uuid()))
            .fetch_all(tx.connection())
            .await?;
            let questions = rows.iter().map(question).collect::<Result<Vec<_>>>()?;
            let (mut tx, are_used) = tx.ask_which_are_still_used(app, &rows, &questions).await?;
            let mut all = Vec::with_capacity(rows.len());
            let mut still_used = Vec::new();
            for ((row, asked), is_used) in rows.iter().zip(questions).zip(are_used) {
                let id = whose(row)?;
                let there = row.try_get::<Option<Json<Account>>, _>("account")?;
                let answer = match said {
                    Said::Yes => asked.answer,
                    Said::No => there.map(|_| YesTo::NotTheirs),
                };
                if said == Said::Yes && is_used.takes_no(answer) {
                    still_used.push(id);
                }
                let answer = answer.filter(|_| whom.contains(&(id, asked.read)));
                let answer = answer.ok_or(ProvisioningFailure::QuestionOld)?;
                let member = Named {
                    id,
                    name: name_in(row, "name")?,
                };
                let event = Event::AccountAnswered {
                    app: is.app.clone(),
                    member,
                    answer,
                    had_by: asked.had_by,
                    beside: asked.beside,
                    was_not_theirs: said == Said::Yes && row.try_get("is_denied")?,
                };
                all.push((answer, asked.is_alone, event, account(row, id)?));
            }
            if all.is_empty() || all.len() != whom.len() {
                return Err(ProvisioningFailure::QuestionOld.into());
            }
            let is_same = all.windows(2).all(|two| match two {
                [(one, ..), (other, ..)] => one == other,
                _ => true,
            });
            if all.len() > 1 && (!is_same || all.iter().any(|(_, is_alone, ..)| *is_alone)) {
                return Err(ProvisioningFailure::OneByOne.into());
            }
            let people = all
                .iter()
                .flat_map(|(_, _, event, _)| event.changes_people());
            if !own.reaches(tx.highest_of(&people.collect::<Vec<_>>()).await?) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            if !still_used.is_empty() {
                still_used.sort_by_key(|id| whom.iter().position(|(one, _)| one == id));
                return Err(ProvisioningFailure::StillUsed(still_used).into());
            }
            if let (Said::No, [(id, _)], [(_, _, _, account)]) = (said, whom, all.as_slice()) {
                tx.keep_that_it_is_not_theirs(app, *id, account).await?;
            } else {
                tx.keep_yeses(app, whom, now).await?;
            }
            // Whoever is at work for one of the others sees by the number that something has happened.
            sqlx::query(
                "UPDATE app_accounts SET wanted = wanted + 1,
                    waits_since = CASE WHEN waits ? 'agreed' THEN $5 ELSE waits_since END,
                    waits = CASE WHEN waits ? 'agreed'
                        THEN jsonb_build_object('step', waits #> '{agreed,step}') ELSE waits END
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY ($3)
                    AND membership_id <> ALL ($4)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(&held)
            .bind(each(whom, |(id, _)| id.as_uuid()))
            .bind(now)
            .execute(tx.connection())
            .await?;
            tx.begin_finds(tx.organization(), Some(app), None).await?;
            for (_, _, event, account) in all {
                tx.record(by.actor(), &event).await?;
                tx.watched.saw_account(account);
            }
            Ok((tx, ()))
        })
        .await
    }
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests;

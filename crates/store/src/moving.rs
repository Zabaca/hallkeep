//! What a move from another login server brings (tickets 31 and 36). An owner says yes to it in person. All else
//! is done at the machine itself, and nothing that answers the network calls it, but for
//! [`Tx::known_again`], which only looks.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use hallkeep_core::{
    Acting, Actor, AllKnownAgain, App, AppBeside, AppHere, AppId, ApprovalFailure, ApprovalState,
    AskedAbout, AskedAgain, Beside, Brought, CameFromThere, Comes, ComesPassword, Event, Failure,
    HereAlready, IdAtApp, IdsLookedAt, IdsMissing, KeptId, KnownAgain, LoginHere, MOVE_LASTS,
    Meets, MembershipId, Mention, Move, MoveId, MoveList, MoveRefused, MoveShown, Moves, Named,
    NewMove, NotAllowed, OrganizationId, OwnerWaits, Permission, PersonId, Ref, Role, SignsInBy,
    Thing, Through, WhyLoginStays, WhyStays, can_be_called, is_back_address, who_waits_in_vain,
};
use sqlx::{AssertSqlSafe, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::called::{Called, if_name_in};
use crate::error::{Error, Result, Taken};
use crate::manage::{ForSecret, app_named, missing};
use crate::scope::{AsPerson, InOrganization, Tx};
use crate::sessions::hold;
use crate::{Store, System};

/// Somebody who came before.
struct CameBefore {
    membership: MembershipId,
    person: PersonId,
    name: String,
    /// The move made them, and they never signed in here.
    waits: bool,
    /// What they signed in as there when they came.
    login: String,
}

/// An id that can be kept, and whose it is.
struct ToKeep<'a> {
    came: CameBefore,
    at_app: &'a IdAtApp,
    /// Another one is kept that the app was never told.
    puts_right: bool,
    /// Somebody else of these has it, or wants the one that they have.
    goes_with_others: bool,
}

/// None when it is kept already.
type Judged<'a> = Result<Option<ToKeep<'a>>, MoveRefused>;

/// Somebody who came with another sign-in name than they have there by now.
struct NameByNow {
    membership: MembershipId,
    name: String,
    kept: String,
    stays: Option<WhyLoginStays>,
    /// Nobody has the one there by now.
    is_free: bool,
}

/// An app's short name, its id, its title, its redirect addresses and the host of its front check.
type HowItSignsIn = (String, Uuid, String, Option<Vec<String>>, Option<String>);

/// So many get another name in one change, unless some of them wait for each other's.
const NAMES_AT_ONCE: usize = 500;

/// Whom somebody meets here. The parts of those who came before and of those who are members are each None when
/// there is none.
#[derive(sqlx::FromRow)]
struct Found {
    id: String,
    waits: Option<bool>,
    has_left: Option<bool>,
    /// Of whoever came before, or else of the member with that address.
    address: Option<String>,
    is_here: Option<bool>,
    address_said: Option<bool>,
    /// The member with that address.
    person: Option<Uuid>,
    came: Option<bool>,
    /// Somebody else who is asked about signs in as the same there.
    twice: bool,
    /// Who came with that name before, by their id there.
    holder: Option<String>,
}

impl Found {
    /// In the order in which [`Store::bring`] looks.
    fn meets(self, names: &BTreeMap<String, NameByNow>) -> Option<(String, Meets)> {
        let address = self.address.unwrap_or_default();
        // Whoever gets another name by the same yes lets go of theirs before anybody new comes.
        let lets_go = |one: &String| names.get(one).is_some_and(|name| name.stays.is_none());
        let holder = self.holder.filter(|one| *one != self.id);
        let is_alike = self.twice || holder.is_some_and(|one| !lets_go(&one));
        let login = names.get(&self.id).map(|name| LoginHere {
            login: name.kept.clone(),
            stays: name.stays.clone(),
        });
        let here = |already| Meets::Here {
            already,
            address,
            login,
        };
        let meets = match (self.waits, self.is_here) {
            (Some(_), _) if self.has_left == Some(true) => Meets::Stays(WhyStays::CameAndLeft),
            (Some(true), _) => here(HereAlready::Waits),
            (Some(false), _) => here(HereAlready::Came),
            _ if is_alike => Meets::Stays(WhyStays::SameLogin),
            (None, Some(false)) => Meets::Stays(WhyStays::LeftHere),
            (None, Some(true)) if self.address_said != Some(true) => {
                Meets::Stays(WhyStays::AddressNotSaid)
            }
            (None, Some(true)) if self.came == Some(true) => Meets::Stays(WhyStays::CameAsAnother),
            (None, Some(true)) => here(HereAlready::Member),
            (None, None) => return None,
        };
        Some((self.id, meets))
    }
}

impl Moves for Store {
    async fn move_shown(&self, by: &Acting, id: MoveId, now: OffsetDateTime) -> Result<MoveShown> {
        self.move_shown(by, id, now).await
    }

    async fn agree_to_move(
        &self,
        by: &Acting,
        id: MoveId,
        print: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<()> {
        self.agree_to_move(by, id, print, now).await
    }
}

impl Store {
    /// Keeps what would be brought, for an owner to read. Nothing comes yet.
    pub async fn ask_for_move(
        &self,
        to: OrganizationId,
        new: &NewMove,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.in_organization(to, |mut tx| async move {
            sqlx::query(
                "INSERT INTO moves (organization_id, id, print, shown, made_at, expires_at)
                VALUES ($1, $2, $3, $4::jsonb, $5, $6)",
            )
            .bind(tx.organization())
            .bind(new.id.as_uuid())
            .bind(new.print.as_slice())
            .bind(&new.shown)
            .bind(now)
            .bind(now + MOVE_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }

    /// The same as an owner reads, for whoever brings it at the machine. None when its day is over.
    pub async fn move_kept(
        &self,
        to: OrganizationId,
        id: MoveId,
        now: OffsetDateTime,
    ) -> Result<Option<Move>> {
        let kept = self.in_organization(to, |mut tx| async move {
            let kept = tx.move_now(id, now).await?;
            Ok((tx, kept))
        });
        match kept.await {
            Err(error) if error == missing(Thing::Approval) => Ok(None),
            kept => kept.map(Some),
        }
    }

    /// Whom of them this organization knows, by their ids there. Whoever is in no answer is new to it, or is
    /// somebody of whom it is not to know more (R43). It is asked before the yes, and [`Self::bring`] asks again.
    pub async fn who_meets(
        &self,
        to: OrganizationId,
        who: &[AskedAbout],
    ) -> Result<BTreeMap<String, Meets>> {
        let ids: Vec<&str> = who.iter().map(|one| one.id_there.as_str()).collect();
        let logins: Vec<&str> = who.iter().map(|one| one.login.as_str()).collect();
        let addresses: Vec<&str> = who.iter().map(|one| one.address.as_str()).collect();
        let (ids, logins, addresses) = (&ids, &logins, &addresses);
        let asked = who
            .iter()
            .map(|one| (one.id_there.as_str(), one.login.as_str(), one.writes_login));
        let asked: &Vec<_> = &asked.collect();
        let looked = self.in_organization(to, |mut tx| async move {
            tx.only_by_index().await?;
            let names = tx.names_by_now(asked).await?;
            // Who came before is that person, whatever their address and their name are there by now.
            let rows: Vec<Found> = sqlx::query_as(
                // Behind a wall Postgres compares no index with what a function makes of each row, and would go
                // through everybody for each of them. So that is made first.
                "WITH asked AS MATERIALIZED (
                    SELECT id, saml_fold(login) AS folded, lower(address COLLATE \"C\") AS address
                    FROM unnest($2::text[], $3::text[], $4::text[]) AS one (id, login, address))
                SELECT asked.id, k.waits, k.has_left,
                    coalesce(k.address, m.address) AS address, m.is_here, m.address_said, m.person_id AS person,
                    m.came,
                    count(*) OVER (PARTITION BY asked.folded) > 1 AS twice,
                    (SELECT o.id_there FROM known_elsewhere o WHERE o.organization_id = $1
                        AND o.folded = asked.folded) AS holder
                FROM asked
                LEFT JOIN LATERAL (
                    SELECT e.was_made AND e.came_at IS NULL AS waits, h.ended_at IS NOT NULL AS has_left,
                        h.address::text AS address
                    FROM known_elsewhere e
                    CROSS JOIN LATERAL (SELECT * FROM memberships WHERE id = e.membership_id OFFSET 0) h
                    WHERE e.organization_id = $1 AND e.place = 'authentik' AND e.id_there = asked.id
                    OFFSET 0) k ON true
                LEFT JOIN LATERAL (
                    SELECT h.ended_at IS NULL AS is_here, h.address_said, h.person_id, h.address::text AS address,
                        EXISTS (SELECT FROM known_elsewhere e
                            WHERE e.organization_id = $1 AND e.membership_id = h.id) AS came
                    FROM (SELECT * FROM memberships WHERE address_key = asked.address OFFSET 0) h
                    WHERE h.organization_id = $1
                    ORDER BY h.ended_at IS NULL DESC, h.address_said DESC, h.id LIMIT 1) m ON true",
            )
            .bind(tx.organization())
            .bind(ids)
            .bind(logins)
            .bind(addresses)
            .fetch_all(tx.connection())
            .await?;
            Ok((tx, (names, rows)))
        });
        let (names, mut rows) = looked.await?;
        // What somebody typed of themselves is not shown by that. Only whom the answer hangs on is asked about.
        let said = rows
            .iter()
            .filter(|one| one.waits.is_none() && one.address_said == Some(true));
        let said = said.filter_map(|one| Some((one.person?, one.address.clone()?)));
        let shown = self.who_has_shown_theirs(said.unzip()).await?;
        for one in &mut rows {
            let is_shown = one.person.is_some_and(|person| shown.contains(&person));
            one.address_said = one.address_said.map(|said| said && is_shown);
        }
        Ok(rows
            .into_iter()
            .filter_map(|one| one.meets(&names))
            .collect())
    }

    /// Those of these people who have shown the address beside them to be theirs. Whoever is at the machine may know.
    async fn who_has_shown_theirs(
        &self,
        (people, addresses): (Vec<Uuid>, Vec<String>),
    ) -> Result<HashSet<Uuid>> {
        if people.is_empty() {
            return Ok(HashSet::new());
        }
        let (people, addresses) = (&people, &addresses);
        self.system(System::Operator, |mut tx| async move {
            let shown: Vec<Uuid> = sqlx::query_scalar(
                "SELECT e.person_id FROM unnest($1::uuid[], $2::text[]) AS one (person, address)
                JOIN person_emails e ON e.person_id = one.person
                    AND e.address_key = lower(one.address COLLATE \"C\")
                WHERE e.verified_at IS NOT NULL",
            )
            .bind(people)
            .bind(addresses)
            .fetch_all(tx.connection())
            .await?;
            Ok((tx, shown.into_iter().collect()))
        })
        .await
    }

    /// Everybody who came to this organization and has not left it since, with what they signed in as there then.
    pub async fn who_came_from_there(&self, to: OrganizationId) -> Result<Vec<CameFromThere>> {
        self.in_organization(to, |mut tx| async move {
            let rows: Vec<(String, String, String, String)> = sqlx::query_as(
                "SELECT e.id_there, coalesce(m.name::text, ''), coalesce(m.address::text, ''), e.name_there
                FROM known_elsewhere e JOIN memberships m
                    ON m.organization_id = e.organization_id AND m.id = e.membership_id
                WHERE e.organization_id = $1 AND e.place = 'authentik' AND m.ended_at IS NULL
                ORDER BY 2, 3",
            )
            .bind(tx.organization())
            .fetch_all(tx.connection())
            .await?;
            let came = rows.into_iter().map(|(id_there, name, address, login)| CameFromThere {
                id_there,
                name,
                address,
                login,
            });
            let came = came.collect();
            Ok((tx, came))
        })
        .await
    }

    /// For which apps no id is kept, by their names: until when, for those that were open to others a short while ago,
    /// and none for those that still are.
    pub async fn no_ids_until(
        &self,
        of: OrganizationId,
    ) -> Result<BTreeMap<String, Option<OffsetDateTime>>> {
        self.in_organization(of, |mut tx| async move {
            let closed = tx.closed_lately(None).await?;
            let ids: Vec<Uuid> = closed.keys().copied().collect();
            let names: Vec<(Uuid, String, bool)> = sqlx::query_as(
                "SELECT * FROM (SELECT a.id, a.name::text, EXISTS (SELECT FROM app_organizations o
                        WHERE o.organization_id = $1 AND o.app_id = a.id AND o.served_organization_id <> $1) AS is_open
                    FROM apps a WHERE a.organization_id = $1) one
                WHERE is_open OR id = ANY($2)",
            )
            .bind(tx.organization())
            .bind(ids)
            .fetch_all(tx.connection())
            .await?;
            let named = names.into_iter();
            let named = named.map(|(id, name, is_open)| {
                let until = closed.get(&id).copied().filter(|_| !is_open);
                (name, until)
            });
            let named = named.collect();
            Ok((tx, named))
        })
        .await
    }

    /// The apps that are here, by their short names: what each is called and how it signs people in.
    pub async fn how_apps_sign_in(
        &self,
        of: OrganizationId,
    ) -> Result<BTreeMap<String, AppBeside>> {
        self.in_organization(of, |mut tx| async move {
            let apps: Vec<HowItSignsIn> = sqlx::query_as(
                "SELECT a.name::text, a.id, coalesce(a.title::text, ''), c.redirect_addresses,
                    (SELECT f.host FROM front_checks f
                        WHERE f.organization_id = a.organization_id AND f.app_id = a.id)
                FROM apps a
                LEFT JOIN oidc_connections c ON c.organization_id = a.organization_id AND c.app_id = a.id
                WHERE a.organization_id = $1",
            )
            .bind(tx.organization())
            .fetch_all(tx.connection())
            .await?;
            let apps = apps.into_iter().map(|(name, id, title, addresses, host)| {
                let addresses = addresses.map(|mut all| {
                    all.retain(|address| !is_back_address(address));
                    all
                });
                let by = match (addresses, host) {
                    (None, _) => SignsInBy::Saml,
                    // One can have both. Its own addresses say more.
                    (Some(none), Some(host)) if none.is_empty() => SignsInBy::FrontCheck(host),
                    (Some(addresses), _) => SignsInBy::Oidc(addresses),
                };
                let id = AppId::from_uuid(id);
                (name, AppBeside { id, title, by })
            });
            let apps = apps.collect();
            Ok((tx, apps))
        })
        .await
    }

    /// Of which apps an owner has read that each may be another than the one of its short name there, and said yes:
    /// what they read of it, as [`MoveList::asks_whether_one`] gave it.
    pub async fn said_to_be_one(&self, of: OrganizationId) -> Result<BTreeMap<AppId, String>> {
        self.in_organization(of, |mut tx| async move {
            let said: Vec<(Uuid, String)> = sqlx::query_as(
                "SELECT app_id, asked FROM said_to_be_one WHERE organization_id = $1",
            )
            .bind(tx.organization())
            .fetch_all(tx.connection())
            .await?;
            let said = said.into_iter();
            let said = said.map(|(id, asked)| (AppId::from_uuid(id), asked));
            Ok((tx, said.collect()))
        })
        .await
    }

    /// Every id that is kept here, at every app that is here.
    pub async fn ids_kept(&self, of: OrganizationId) -> Result<Vec<KeptId>> {
        self.in_organization(of, |mut tx| async move {
            let organization = tx.organization();
            // Each table by itself: right after a move Postgres can take one of them for empty, and would go through
            // it anew for everybody.
            let there: Vec<(Uuid, String)> = sqlx::query_as(
                "SELECT person_id, id_there FROM known_elsewhere
                WHERE organization_id = $1 AND place = 'authentik'",
            )
            .bind(organization)
            .fetch_all(tx.connection())
            .await?;
            let there: HashMap<Uuid, String> = there.into_iter().collect();
            let members: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
                "SELECT person_id, coalesce(name::text, ''), coalesce(address::text, ''), ended_at IS NULL
                FROM memberships WHERE organization_id = $1",
            )
            .bind(organization)
            .fetch_all(tx.connection())
            .await?;
            let members = members.into_iter();
            let members: HashMap<Uuid, _> = members
                .map(|(person, name, address, is_here)| (person, (name, address, is_here)))
                .collect();
            // An app that was removed has no name any more, and its ids are there for some time yet.
            let kept: Vec<(Option<String>, Uuid, String, bool)> = sqlx::query_as(
                "SELECT (SELECT a.name::text FROM apps a WHERE a.organization_id = $1 AND a.id = i.app_id),
                    i.person_id, i.called, i.told_at IS NOT NULL
                FROM app_person_ids i WHERE i.organization_id = $1",
            )
            .bind(organization)
            .fetch_all(tx.connection())
            .await?;
            let kept = kept.into_iter().filter_map(|(app, person, called, told)| {
                let member = members.get(&person).cloned();
                let (name, address, is_here) = member.unwrap_or_default();
                Some(KeptId {
                    app: app?,
                    id_there: there.get(&person).cloned(),
                    name,
                    address,
                    called,
                    is_here,
                    told,
                })
            });
            let kept = kept.collect();
            Ok((tx, kept))
        })
        .await
    }

    /// The owners whose password from there stays past its time, though nobody has used it: just those whom
    /// [`Self::end_unused_passwords`] passes over for this organization.
    pub async fn owners_who_wait(&self, to: OrganizationId) -> Result<Vec<OwnerWaits>> {
        self.in_organization(to, |tx| tx.owners_who_wait()).await
    }

    /// For an owner alone: it names people whom nobody here knows yet. With it, whether they signed in lately
    /// enough to say yes to it.
    pub async fn move_shown(
        &self,
        by: &Acting,
        id: MoveId,
        now: OffsetDateTime,
    ) -> Result<MoveShown> {
        if by.role() != Role::Owner {
            return Err(NotAllowed::AboveOwnRole.into());
        }
        self.read(by, |mut tx| async move {
            let of = tx.move_now(id, now).await?;
            let rules = tx.rules(None).await?.rules;
            let lately = match by.through() {
                Through::Session { person, session } => {
                    tx.signed_in_lately(person, session, now).await?
                }
                _ => Err(ApprovalFailure::ForPeople),
            };
            Ok((tx, MoveShown { of, lately, rules }))
        })
        .await
    }

    /// An owner's yes, in person, to what they were shown. It is good for as long as that is kept.
    pub async fn agree_to_move(
        &self,
        by: &Acting,
        id: MoveId,
        print: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<()> {
        self.change(by, Permission::ManagePeople, |mut tx, judged| async move {
            let (Actor::Person(member), Through::Session { person, session }) =
                (by.actor(), by.through())
            else {
                return Err(ApprovalFailure::ForPeople.into());
            };
            if !judged.reaches(Role::Owner) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            let shown = tx.move_now(id, now).await?;
            let over = if shown.agreed.is_some() {
                Some(ApprovalState::Approved)
            } else if shown.print != print {
                Some(ApprovalState::Outdated)
            } else {
                None
            };
            if let Some(over) = over {
                return Err(ApprovalFailure::NoLongerWaits(over).into());
            }
            tx.signed_in_lately(person, session, now).await??;
            sqlx::query(
                "UPDATE moves SET agreed_by = $3, agreed_at = $4
                WHERE organization_id = $1 AND id = $2",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .bind(member.as_uuid())
            .bind(now)
            .execute(tx.connection())
            .await?;
            // A list that cannot be read asked nothing, and then the next page asks.
            let list = serde_json::from_str::<MoveList>(&shown.shown).ok();
            let asked = list.iter().flat_map(MoveList::asks_whether_one);
            let (apps, asked): (Vec<_>, Vec<_>) =
                asked.map(|(app, asked)| (app.as_uuid(), asked)).unzip();
            sqlx::query(
                "INSERT INTO said_to_be_one (organization_id, app_id, asked, said_at)
                SELECT a.organization_id, a.id, r.asked, $4
                FROM unnest($2::uuid[], $3::text[]) AS r (id, asked)
                JOIN apps a ON a.organization_id = $1 AND a.id = r.id
                ON CONFLICT (organization_id, app_id)
                    DO UPDATE SET asked = excluded.asked, said_at = excluded.said_at",
            )
            .bind(tx.organization())
            .bind(apps)
            .bind(asked)
            .bind(now)
            .execute(tx.connection())
            .await?;
            tx.record(by.actor(), &Event::MoveAgreed { id }).await?;
            Ok((tx, ()))
        })
        .await
    }

    /// As whom somebody came before, for whoever seals something for them.
    pub async fn who_came(&self, to: OrganizationId, id_there: &str) -> Result<Option<PersonId>> {
        self.in_organization(to, |mut tx| async move {
            let came = tx.came_before(id_there).await?;
            Ok((tx, came.map(|came| came.person)))
        })
        .await
    }

    /// Brings one person, all of them or nothing. `print` is of what is there now, so nobody comes by a yes to
    /// something else.
    pub async fn bring(
        &self,
        to: OrganizationId,
        by: (MoveId, [u8; 32]),
        who: &Comes,
        now: OffsetDateTime,
    ) -> Result<Result<Brought, MoveRefused>> {
        let brought = self.in_organization(to, |mut tx| async move {
            tx.hold().await?;
            if let Err(refused) = tx.is_agreed(by, now).await? {
                return Ok((tx, Err(refused)));
            }
            let password = who.password.as_ref().filter(|password| {
                now < password.unused_until && !matches!(password.beside, Beside::Other)
            });
            if let Some(came) = tx.came_before(&who.id_there).await? {
                if came.person != who.person {
                    return Ok((tx, Err(MoveRefused::CameAsAnother)));
                }
                return tx.bring_again(came, password, now).await;
            }
            if tx.is_name_there_taken(&who.name_there).await? {
                return Ok((tx, Err(MoveRefused::NameTaken)));
            }
            if let Some((member, person, is_here)) = tx.member_at(&who.address).await? {
                if is_here {
                    return tx.was_here(member, person, who, now).await;
                }
                return Ok((tx, Err(MoveRefused::Left)));
            }
            let finding = tx.enter(System::FindPerson).await?;
            // Of somebody who belongs nowhere any more it is taken, as when it is shown by a letter.
            let (finding, is_free) = finding.let_go(&who.address, now).await?;
            if !is_free {
                let tx = finding.in_organization(to).await?;
                return Ok((tx, Err(MoveRefused::BelongsElsewhere)));
            }
            let mut joining = finding.joining(to, who.person).await?;
            // It signs them in. That it is theirs they say themselves, before any app is told it (R43).
            let made = joining.join_as_new_person(&who.name, &who.address, false, Some(now), now);
            let membership = made.await?;
            let mut own = joining.as_person(who.person).await?;
            if let Some(password) = password {
                own.bring_password(password, now).await?;
            }
            let mut tx = own.in_organization(to).await?;
            tx.was_there(membership, who.person, who, None).await?;
            let member = Named {
                id: membership,
                name: who.name.clone(),
            };
            let event = Event::MemberBrought {
                member,
                was_here: false,
                with_password: password.is_some(),
            };
            tx.record(Actor::Operator, &event).await?;
            Ok((tx, Ok(Brought::New(membership))))
        });
        match brought.await {
            // Somebody has shown at the same moment that it is theirs.
            Err(Error::Taken(Taken::Address)) => Ok(Err(MoveRefused::BelongsElsewhere)),
            brought => brought,
        }
    }

    /// Gives those who came the sign-in names that they have there by now, by their ids there. Whoever has it already
    /// is passed over. The answer is who does not get it. It is asked for before anybody new is brought, who can have
    /// a name that is let go of here. When it is broken off, those who have theirs keep it, and the next time goes on.
    ///
    /// It takes an owner's yes as [`Store::bring`] does.
    pub async fn put_names_right(
        &self,
        to: OrganizationId,
        by: (MoveId, [u8; 32]),
        logins: &BTreeMap<String, String>,
        now: OffsetDateTime,
    ) -> Result<Result<BTreeMap<String, MoveRefused>, MoveRefused>> {
        loop {
            match self.put_some_names_right(to, by, logins, now).await? {
                Ok(None) => {}
                Ok(Some(refused)) => return Ok(Ok(refused)),
                Err(refused) => return Ok(Err(refused)),
            }
        }
    }

    /// None when there are more. Nobody whose name it changes begins a sign-in meanwhile, so it takes no more of them
    /// at once than it has to: as long as there are many whose new name nobody has, some of those. Then all the
    /// others by one statement, since two of them can have each other's.
    async fn put_some_names_right(
        &self,
        to: OrganizationId,
        by: (MoveId, [u8; 32]),
        logins: &BTreeMap<String, String>,
        now: OffsetDateTime,
    ) -> Result<Result<Option<BTreeMap<String, MoveRefused>>, MoveRefused>> {
        self.in_organization(to, |mut tx| async move {
            tx.hold().await?;
            if let Err(refused) = tx.is_agreed(by, now).await? {
                return Ok((tx, Err(refused)));
            }
            tx.only_by_index().await?;
            // Whether they can write it themselves the owner has read.
            let asked = logins.iter();
            let asked: Vec<_> = asked.map(|(id, login)| (&**id, &**login, false)).collect();
            let names = tx.names_by_now(&asked).await?;
            let right = names.iter().filter(|(_, name)| name.stays.is_none());
            let free = right.clone().filter(|(_, name)| name.is_free);
            let is_all = free.clone().count() < NAMES_AT_ONCE;
            let (free, right) = (free.take(NAMES_AT_ONCE), right.filter(|_| is_all));
            let these: BTreeSet<_> = free.chain(right).map(|(id, _)| id.clone()).collect();
            let members = these.iter().filter_map(|id| names.get(id));
            tx.hold_members(members.map(|name| name.membership)).await?;
            // An app can have been told it since they were looked at.
            let mut refused = BTreeMap::new();
            let mut members = Vec::new();
            let mut by_now = Vec::new();
            let mut changed = Vec::new();
            for (id, name) in tx.names_by_now(&asked).await? {
                let why = match name.stays {
                    None if these.contains(&id) => {
                        members.push(name.membership.as_uuid());
                        by_now.extend(logins.get(&id));
                        changed.push(Named {
                            id: name.membership,
                            name: name.name,
                        });
                        continue;
                    }
                    // Only with more to come, but for whoever was in nobody's way a moment ago.
                    None => continue,
                    Some(WhyLoginStays::Told(_)) => MoveRefused::NameTold,
                    Some(WhyLoginStays::Taken) => MoveRefused::NameTaken,
                    Some(WhyLoginStays::TheyWriteIt) => MoveRefused::NameWritten,
                };
                refused.insert(id, why);
            }
            sqlx::query(
                "UPDATE known_elsewhere k SET name_there = one.login
                FROM unnest($2::uuid[], $3::text[]) AS one (member, login)
                WHERE k.organization_id = $1 AND k.membership_id = one.member",
            )
            .bind(tx.organization())
            .bind(&members)
            .bind(&by_now)
            .execute(tx.connection())
            .await?;
            for member in changed {
                let event = Event::BroughtNameChanged { member };
                tx.record(Actor::Operator, &event).await?;
            }
            Ok((tx, Ok(is_all.then_some(refused))))
        })
        .await
    }

    /// What would come of keeping these ids, for all of them at once and before any is kept. None when the app is
    /// not here. Nobody waits for it, so what it says can be another by the time they are kept: that looks again.
    pub async fn look_at_app_person_ids(
        &self,
        of: OrganizationId,
        app: &Ref<AppId>,
        known: &BTreeMap<String, IdAtApp>,
    ) -> Result<Option<Result<IdsLookedAt, MoveRefused>>> {
        self.in_organization(of, |mut tx| async move {
            let id = match tx.app(app).await {
                Ok(app) => app.id,
                Err(error) if error == missing(Thing::App) => return Ok((tx, None)),
                Err(error) => return Err(error),
            };
            if let Some(refused) = tx.keeps_no_ids(id).await? {
                return Ok((tx, Some(Err(refused))));
            }
            let mut looked = IdsLookedAt::default();
            for (who, one) in tx.ids_judged(id, known, false).await? {
                match one {
                    Ok(Some(one)) => {
                        if one.goes_with_others {
                            looked.together.insert(who.to_owned());
                        }
                    }
                    Ok(None) => {
                        looked.kept.insert(who.to_owned());
                    }
                    Err(refused) => {
                        looked.refused.insert(who.to_owned(), refused);
                    }
                }
            }
            Ok((tx, Some(Ok(looked))))
        })
        .await
    }

    /// Keeps as whom an app knew those who came, each by their id there. It is done before the app is opened from
    /// here, for all of these or for nobody. Whoever comes with a login is told by it to the app too, as before. A
    /// refusal says whom it is about, if one person. Nobody of them begins a sign-in to an app meanwhile, so
    /// whoever has many gives them in portions. Those of [`IdsLookedAt::together`] come first and all at once: two of
    /// them can have each other's.
    ///
    /// It takes an owner's yes to a move as [`Store::bring`] does, whose print is of these ids too. For an app that
    /// comes after the day of the first, there is another.
    pub async fn keep_app_person_ids(
        &self,
        of: OrganizationId,
        by: (MoveId, [u8; 32]),
        app: &Ref<AppId>,
        known: &BTreeMap<String, IdAtApp>,
        now: OffsetDateTime,
    ) -> Result<Result<(), (Option<String>, MoveRefused)>> {
        self.in_organization(of, |mut tx| async move {
            tx.hold().await?;
            if let Err(refused) = tx.is_agreed(by, now).await? {
                return Ok((tx, Err((None, refused))));
            }
            let id = tx.hold_app(app).await?;
            // Nor does another organization come to it meanwhile, by which all of these would count as told.
            sqlx::query("SELECT FROM apps WHERE organization_id = $1 AND id = $2 FOR UPDATE")
                .bind(tx.organization())
                .bind(id.as_uuid())
                .execute(tx.connection())
                .await?;
            if let Some(refused) = tx.keeps_no_ids(id).await? {
                return Ok((tx, Err((None, refused))));
            }
            let new = match tx.ids_to_keep(id, known).await? {
                Ok(new) => new,
                Err((who, refused)) => return Ok((tx, Err((Some(who), refused)))),
            };
            let people: Vec<_> = new.iter().map(|one| one.came.person.as_uuid()).collect();
            let called: Vec<_> = new.iter().map(|one| one.at_app.called.as_str()).collect();
            let tells: Vec<_> = new.iter().map(|one| one.at_app.login.is_some()).collect();
            let wrong = new.iter().filter(|one| one.puts_right);
            let wrong: Vec<_> = wrong.map(|one| one.came.person.as_uuid()).collect();
            sqlx::query(
                "DELETE FROM app_person_ids WHERE organization_id = $1 AND app_id = $2 AND person_id = ANY($3)",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .bind(wrong)
            .execute(tx.connection())
            .await?;
            sqlx::query(
                "INSERT INTO app_person_ids (organization_id, app_id, person_id, called, tells_name)
                SELECT $1, $2, person, called, tells
                FROM unnest($3::uuid[], $4::text[], $5::boolean[]) AS one (person, called, tells)",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .bind(people)
            .bind(called)
            .bind(tells)
            .execute(tx.connection())
            .await?;
            let app = tx.app(&Ref::Id(id)).await?;
            for ToKeep { came, .. } in new {
                let event = Event::AppPersonIdKept {
                    app: Mention {
                        id,
                        name: app.name.clone(),
                        title: app.title.clone(),
                    },
                    member: Named {
                        id: came.membership,
                        name: came.name,
                    },
                };
                tx.record(Actor::Operator, &event).await?;
            }
            Ok((tx, Ok(())))
        })
        .await
    }

    /// Ends the passwords that a move brought and that nobody used in their time, and says how many. That of the
    /// last owner who could get in stays until there is another, or another way in for them.
    pub(crate) async fn end_unused_passwords(&self) -> Result<u64> {
        const PORTION: usize = 1000;
        let mut ended = 0;
        for _ in 0..100 {
            let over: Vec<Uuid> = self
                .system(System::Upkeep, |mut tx| async move {
                    let over = sqlx::query_scalar(
                        "SELECT person_id FROM passwords WHERE unused_until < now()
                        ORDER BY unused_until LIMIT $1",
                    )
                    .bind(i64::try_from(PORTION).unwrap_or(i64::MAX))
                    .fetch_all(tx.connection())
                    .await?;
                    Ok((tx, over))
                })
                .await?;
            let before = ended;
            for person in &over {
                let person = PersonId::from_uuid(*person);
                let end = |tx: Tx<AsPerson>| tx.end_unused_password();
                ended += u64::from(self.as_person(person, end).await?);
            }
            if over.len() < PORTION || ended == before {
                break;
            }
        }
        Ok(ended)
    }
}

impl Tx<InOrganization> {
    /// See [`Store::owners_who_wait`].
    pub(crate) async fn owners_who_wait(self) -> Result<(Self, Vec<OwnerWaits>)> {
        let mut tx = self;
        let to = OrganizationId::from_uuid(tx.organization());
        let owners: Vec<(Uuid, Uuid, String, String)> = sqlx::query_as(
            "SELECT m.id, m.person_id, coalesce(m.name::text, ''), coalesce(m.address::text, '')
            FROM roles r
            JOIN membership_roles h ON h.organization_id = r.organization_id AND h.role_id = r.id
            JOIN memberships m ON m.organization_id = h.organization_id AND m.id = h.membership_id
            WHERE r.organization_id = $1 AND r.app_id IS NULL AND r.key = 'owner'
                AND m.ended_at IS NULL AND EXISTS (SELECT FROM known_elsewhere e
                    WHERE e.organization_id = $1 AND e.membership_id = m.id
                        AND e.was_made AND e.came_at IS NULL)
            ORDER BY 3, 4",
        )
        .bind(tx.organization())
        .fetch_all(tx.connection())
        .await?;
        let mut wait = Vec::new();
        for (member, person, name, address) in owners {
            if !tx
                .keeps_unused_password(MembershipId::from_uuid(member))
                .await?
            {
                continue;
            }
            let mut them = tx.as_person(PersonId::from_uuid(person)).await?;
            // Whoever needs a letter has none.
            let is_unused: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM passwords
                    WHERE person_id = $1 AND unused_until IS NOT NULL)",
            )
            .bind(person)
            .fetch_one(them.connection())
            .await?;
            tx = them.in_organization(to).await?;
            if is_unused {
                wait.push(OwnerWaits { name, address });
            }
        }
        Ok((tx, wait))
    }

    /// An owner's stays while no other owner counts, whatever this one has or has shown elsewhere: that it ended
    /// is in the log, which would tell it (refusal R43).
    async fn keeps_unused_password(&mut self, owner: MembershipId) -> Result<bool> {
        Ok(!self.has_other_owner(owner).await?)
    }

    /// One whose time is not over.
    async fn move_now(&mut self, id: MoveId, now: OffsetDateTime) -> Result<Move> {
        let row = sqlx::query(
            "SELECT v.print, v.shown::text, v.made_at, v.expires_at, v.agreed_at, v.agreed_by, m.name::text
            FROM moves v LEFT JOIN memberships m
                ON m.organization_id = v.organization_id AND m.id = v.agreed_by
            WHERE v.organization_id = $1 AND v.id = $2 AND v.expires_at > $3",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(missing(Thing::Approval))?;
        let by: Option<Uuid> = row.try_get("agreed_by")?;
        let at: Option<OffsetDateTime> = row.try_get("agreed_at")?;
        let by = by
            .map(MembershipId::from_uuid)
            .zip(if_name_in(&row, "name")?);
        Ok(Move {
            id,
            print: row.try_get("print")?,
            shown: row.try_get("shown")?,
            made_at: row.try_get("made_at")?,
            expires_at: row.try_get("expires_at")?,
            agreed: by.map(|(id, name)| Named { id, name }).zip(at),
        })
    }

    /// Whether somebody who is an owner still has said yes to this, and to nothing else.
    async fn is_agreed(
        &mut self,
        (id, print): (MoveId, [u8; 32]),
        now: OffsetDateTime,
    ) -> Result<Result<(), MoveRefused>> {
        let agreed: Option<bool> = sqlx::query_scalar(
            "SELECT v.print = $3 FROM moves v
            JOIN memberships m ON m.organization_id = v.organization_id AND m.id = v.agreed_by
            JOIN membership_roles h ON h.organization_id = m.organization_id AND h.membership_id = m.id
            JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
            WHERE v.organization_id = $1 AND v.id = $2 AND v.agreed_at IS NOT NULL AND v.expires_at > $4
                AND m.ended_at IS NULL AND r.app_id IS NULL AND r.key = 'owner'",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(print.as_slice())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        Ok(match agreed {
            Some(true) => Ok(()),
            Some(false) => Err(MoveRefused::Changed),
            None => Err(MoveRefused::NotAgreed),
        })
    }

    async fn came_before(&mut self, id_there: &str) -> Result<Option<CameBefore>> {
        let all = self.came(&[id_there]).await?;
        Ok(all.into_values().next())
    }

    /// Those who came, by their id there.
    async fn came(&mut self, ids: &[&str]) -> Result<HashMap<String, CameBefore>> {
        // Each is looked up by itself. Right after a move Postgres can take both tables for empty, and would
        // compare each row of the one with each of the other.
        let rows: Vec<(String, Uuid, Uuid, Called, bool, String)> = sqlx::query_as(
            "SELECT k.id_there, k.membership_id, k.person_id, m.name::text,
                k.was_made AND k.came_at IS NULL AND m.ended_at IS NULL, k.name_there
            FROM unnest($2::text[]) AS asked (id)
            CROSS JOIN LATERAL (SELECT * FROM known_elsewhere k
                WHERE k.organization_id = $1 AND k.place = 'authentik' AND k.id_there = asked.id OFFSET 0) k
            CROSS JOIN LATERAL (SELECT * FROM memberships m
                WHERE m.organization_id = $1 AND m.id = k.membership_id OFFSET 0) m",
        )
        .bind(self.organization())
        .bind(ids)
        .fetch_all(self.connection())
        .await?;
        let each = |(id_there, membership, person, Called(name), waits, login)| {
            let came = CameBefore {
                membership: MembershipId::from_uuid(membership),
                person: PersonId::from_uuid(person),
                name,
                waits,
                login,
            };
            (id_there, came)
        };
        Ok(rows.into_iter().map(each).collect())
    }

    /// Those of them who came with another sign-in name than the one there by now, each with whether that one can
    /// take its place. They are given with whether they can write it themselves.
    async fn names_by_now(
        &mut self,
        asked: &[(&str, &str, bool)],
    ) -> Result<BTreeMap<String, NameByNow>> {
        #[derive(sqlx::FromRow)]
        struct Row {
            id: String,
            membership: Uuid,
            called: Called,
            kept: String,
            twice: bool,
            holder: Option<String>,
            /// Of each app that was told the name that is kept. One that is removed has no short name.
            apps: Vec<String>,
            titles: Vec<String>,
        }
        let ids: Vec<&str> = asked.iter().map(|(id, ..)| *id).collect();
        let logins: Vec<&str> = asked.iter().map(|(_, login, _)| *login).collect();
        let rows: Vec<Row> = sqlx::query_as(
            // As in `who_meets`.
            "WITH asked AS MATERIALIZED (
                SELECT id, login, saml_fold(login) AS folded,
                    count(*) OVER (PARTITION BY saml_fold(login)) > 1 AS twice
                FROM unnest($2::text[], $3::text[]) AS one (id, login))
            SELECT asked.id, m.id AS membership, m.name::text AS called, k.name_there AS kept, asked.twice,
                (SELECT o.id_there FROM known_elsewhere o WHERE o.organization_id = $1
                    AND o.folded = asked.folded AND o.id_there <> asked.id) AS holder,
                told.apps, told.titles
            FROM asked
            CROSS JOIN LATERAL (SELECT * FROM known_elsewhere k
                WHERE k.organization_id = $1 AND k.place = 'authentik' AND k.id_there = asked.id OFFSET 0) k
            CROSS JOIN LATERAL (SELECT * FROM memberships m
                WHERE m.organization_id = $1 AND m.id = k.membership_id OFFSET 0) m
            CROSS JOIN LATERAL (
                SELECT coalesce(array_agg(coalesce(a.name::text, '') ORDER BY a.name, i.app_id), '{}') AS apps,
                    coalesce(array_agg(coalesce(a.title::text, 'an app that was removed')
                        ORDER BY a.name, i.app_id), '{}') AS titles
                FROM app_person_ids i LEFT JOIN apps a ON a.organization_id = $1 AND a.id = i.app_id
                WHERE i.organization_id = $1 AND i.person_id = k.person_id AND i.told_at IS NOT NULL
                    AND tells_the_name(i, k.folded)) told
            WHERE k.name_there <> asked.login AND m.ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(ids)
        .bind(logins)
        .fetch_all(self.connection())
        .await?;
        let writes: HashSet<&str> = asked
            .iter()
            .filter_map(|(id, _, writes)| writes.then_some(*id))
            .collect();
        let mut names = BTreeMap::new();
        let mut holders = BTreeMap::new();
        for row in rows {
            let told = row.apps.into_iter().zip(row.titles);
            let told = told.map(|(name, title)| AppHere {
                name: (!name.is_empty()).then_some(name),
                title,
            });
            let told: Vec<_> = told.collect();
            let is_free = row.holder.is_none();
            let stays = if !told.is_empty() {
                Some(WhyLoginStays::Told(told))
            } else if writes.contains(row.id.as_str()) {
                Some(WhyLoginStays::TheyWriteIt)
            } else if row.twice {
                Some(WhyLoginStays::Taken)
            } else {
                holders.insert(row.id.clone(), row.holder);
                None
            };
            let name = NameByNow {
                membership: MembershipId::from_uuid(row.membership),
                name: row.called.0,
                kept: row.kept,
                stays,
                is_free,
            };
            names.insert(row.id, name);
        }
        let wants = holders
            .iter()
            .map(|(one, holder)| (one.as_str(), holder.as_deref()));
        for one in who_waits_in_vain(&wants.collect()) {
            if let Some(name) = names.get_mut(one) {
                name.stays = Some(WhyLoginStays::Taken);
            }
        }
        Ok(names)
    }

    /// Nobody of them begins a sign-in to an app from this organization until this is done.
    async fn hold_members(&mut self, who: impl Iterator<Item = MembershipId>) -> Result<()> {
        let members: Vec<Uuid> = who.map(MembershipId::as_uuid).collect();
        sqlx::query(
            "SELECT FROM memberships WHERE organization_id = $1 AND id = ANY($2) ORDER BY id FOR UPDATE",
        )
        .bind(self.organization())
        .bind(members)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn is_name_there_taken(&mut self, name: &str) -> Result<bool> {
        let is_taken = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM known_elsewhere
                WHERE organization_id = $1 AND folded = saml_fold($2))",
        )
        .bind(self.organization())
        .bind(name);
        Ok(is_taken.fetch_one(self.connection()).await?)
    }

    /// Keeps who somebody was there. `here_since` when the move did not make them.
    async fn was_there(
        &mut self,
        member: MembershipId,
        person: PersonId,
        who: &Comes,
        here_since: Option<OffsetDateTime>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there,
                name_there, was_made, came_at)
            VALUES ($1, $2, $3, 'authentik', $4, $5, $6::timestamptz IS NULL, $6)",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .bind(person.as_uuid())
        .bind(&who.id_there)
        .bind(&who.name_there)
        .bind(here_since)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The member whom this organization shows with an address, and whether they are here still. It goes by nothing
    /// but what the organization has written itself, before it is asked who has shown the address anywhere:
    /// otherwise the answer would tell of an address that an admin guessed whether it is right (R43).
    async fn member_at(&mut self, address: &str) -> Result<Option<(MembershipId, PersonId, bool)>> {
        let found: Option<(Uuid, Uuid, bool)> = sqlx::query_as(
            "SELECT id, person_id, ended_at IS NULL FROM memberships
            WHERE organization_id = $1 AND address_key = lower($2 COLLATE \"C\")
            ORDER BY ended_at IS NULL DESC, address_said DESC, id LIMIT 1",
        )
        .bind(self.organization())
        .bind(address)
        .fetch_optional(self.connection())
        .await?;
        Ok(found.map(|(member, person, is_here)| {
            let (member, person) = (MembershipId::from_uuid(member), PersonId::from_uuid(person));
            (member, person, is_here)
        }))
    }

    /// Somebody who is a member keeps all that they have, and it is only kept who they were there.
    async fn was_here(
        mut self,
        member: MembershipId,
        person: PersonId,
        who: &Comes,
        now: OffsetDateTime,
    ) -> Result<(Self, Result<Brought, MoveRefused>)> {
        let found: (Called, bool, bool) = sqlx::query_as(
            "SELECT m.name::text, EXISTS (SELECT FROM known_elsewhere k
                    WHERE k.organization_id = m.organization_id AND k.membership_id = m.id),
                m.address_said
            FROM memberships m WHERE m.organization_id = $1 AND m.id = $2",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let (Called(name), came_as_another, is_said) = found;
        // Without their word nothing is asked of what they have shown, and the answer is the same either way (R43).
        let is_shown = "SELECT EXISTS (SELECT FROM person_emails WHERE person_id = $1
            AND verified_at IS NOT NULL AND address_key = lower($2 COLLATE \"C\"))";
        let is_shown = sqlx::query_scalar(is_shown)
            .bind(person.as_uuid())
            .bind(who.address.clone());
        if !is_said || !self.ask_as(person, is_shown).await? {
            return Ok((self, Err(MoveRefused::NotSaid)));
        }
        if came_as_another {
            return Ok((self, Err(MoveRefused::CameAsAnother)));
        }
        self.was_there(member, person, who, Some(now)).await?;
        let event = Event::MemberBrought {
            member: Named { id: member, name },
            was_here: true,
            with_password: false,
        };
        self.record(Actor::Operator, &event).await?;
        Ok((self, Ok(Brought::WasHere(member))))
    }

    /// Whoever has not come yet can have another password there by now, or another second step, or none any more.
    /// So both are taken anew each time: what they had there before could be known to somebody else, and a password
    /// alone opens nothing here for whoever is asked for more there.
    async fn bring_again(
        self,
        came: CameBefore,
        password: Option<&ComesPassword>,
        now: OffsetDateTime,
    ) -> Result<(Self, Result<Brought, MoveRefused>)> {
        let done = Ok(Brought::Again(came.membership));
        if !came.waits {
            return Ok((self, done));
        }
        let to = OrganizationId::from_uuid(self.organization());
        let mut own = self.as_person(came.person).await?;
        hold(came.person).fetch_optional(own.connection()).await?;
        let is_done = own.replace_brought_password(password, now).await?;
        let mut tx = own.in_organization(to).await?;
        if is_done {
            let event = Event::MemberBrought {
                member: Named {
                    id: came.membership,
                    name: came.name,
                },
                was_here: false,
                with_password: password.is_some(),
            };
            tx.record(Actor::Operator, &event).await?;
        }
        Ok((tx, done))
    }

    /// Why no id can be kept for this app at all.
    ///
    /// Who opened it through another organization cannot be seen from this one. Nor is it said by whether an id is
    /// kept, so it goes by the closing alone.
    async fn keeps_no_ids(&mut self, app: AppId) -> Result<Option<MoveRefused>> {
        let (uses_saml, serves_others): (bool, bool) = sqlx::query_as(
            "SELECT EXISTS (SELECT FROM saml_connections WHERE organization_id = $1 AND app_id = $2),
                EXISTS (SELECT FROM app_organizations
                    WHERE organization_id = $1 AND app_id = $2 AND served_organization_id <> $1)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        Ok(match (uses_saml, serves_others) {
            (true, _) => Some(MoveRefused::UsesSaml),
            (_, true) => Some(MoveRefused::ServesOthers),
            _ => {
                let until = self.closed_lately(Some(app)).await?;
                until
                    .get(&app.as_uuid())
                    .copied()
                    .map(MoveRefused::ServedOthers)
            }
        })
    }

    /// The apps that were closed to another organization within the last day, each with the end of the day after the
    /// last closing. The log has it, whichever of the two closed it, and nothing that the other one does makes it
    /// longer. An offer that was taken back before its answer is written there in the same way: then the last that the
    /// log has of the two before it is the offer.
    async fn closed_lately(&mut self, app: Option<AppId>) -> Result<HashMap<Uuid, OffsetDateTime>> {
        // Up to the full minute, as it is said.
        let rows: Vec<(Uuid, OffsetDateTime)> = sqlx::query_as(
            "SELECT app, until FROM (
                SELECT (l.details #>> '{app,id}')::uuid AS app,
                    max(date_trunc('minute', l.at + interval '1 day 1 minute')) AS until
                FROM audit_log l
                WHERE l.organization_id = $1 AND l.kind = 'app_closed_to' AND l.at > now() - interval '25 hours'
                    AND ($2::uuid IS NULL OR l.details #>> '{app,id}' = $2::text)
                    AND l.details #>> '{organization,id}' <> $1::text
                    AND (SELECT o.kind FROM audit_log o
                        WHERE o.organization_id = $1 AND o.kind IN ('app_offered', 'app_offer_answered')
                            AND o.id < l.id AND o.details #>> '{app,id}' = l.details #>> '{app,id}'
                            AND coalesce(o.details #>> '{to,id}', o.details #>> '{by,id}')
                                = l.details #>> '{organization,id}'
                        ORDER BY o.id DESC LIMIT 1) IS DISTINCT FROM 'app_offered'
                GROUP BY 1) AS closed
            WHERE until > now()",
        )
        .bind(self.organization())
        .bind(app.map(AppId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        Ok(rows.into_iter().collect())
    }

    /// Those of these members of whom the app was told from here.
    async fn told_here(&mut self, app: AppId, members: &[Uuid]) -> Result<HashSet<Uuid>> {
        let told: Vec<Uuid> = sqlx::query_scalar(
            "SELECT membership_id FROM app_sessions
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY($3)
            UNION SELECT membership_id FROM last_opened
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY($3)
            UNION SELECT membership_id FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY($3)
                    AND (account_id IS NOT NULL OR known_as <> '{}' OR unsure_since IS NOT NULL)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(members)
        .fetch_all(self.connection())
        .await?;
        Ok(told.into_iter().collect())
    }

    /// As [`Organizations::known_again`](hallkeep_core::Organizations::known_again) says it.
    pub(crate) async fn known_again(
        mut self,
        app: AppId,
        asked: &[AskedAgain],
    ) -> Result<(Self, AllKnownAgain)> {
        /// Whose membership it is, and the id that is kept for the app. Then who they were there, what they signed in
        /// as if the app is told that, and the same where it is only the id as well.
        type Kept = (
            Uuid,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        self.only_by_index().await?;
        let members: Vec<Uuid> = asked.iter().map(|one| one.person.as_uuid()).collect();
        let rows: Vec<Kept> = sqlx::query_as(
            "SELECT m.id, i.called, k.id_there,
                CASE WHEN i.tells_name THEN k.name_there END,
                CASE WHEN tells_the_name(i, k.folded) THEN k.name_there END
            FROM memberships m
            LEFT JOIN app_person_ids i
                ON i.organization_id = $1 AND i.app_id = $2 AND i.person_id = m.person_id
            LEFT JOIN known_elsewhere k
                ON k.organization_id = $1 AND k.person_id = m.person_id AND k.place = 'authentik'
            WHERE m.organization_id = $1 AND m.id = ANY($3) AND m.ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(&members)
        .fetch_all(self.connection())
        .await?;
        let here = self.told_here(app, &members).await?;
        let kept: HashMap<Uuid, Kept> = rows.into_iter().map(|one| (one.0, one)).collect();
        let judge = |one: &AskedAgain| {
            let of = kept.get(&one.person.as_uuid());
            let (member, called, came_as, name, told_name) =
                of.ok_or_else(|| missing(Thing::Person))?;
            let Some(there) = &one.there else {
                return Ok(match came_as {
                    Some(_) => KnownAgain::FromThere,
                    None => KnownAgain::OnlyHere,
                });
            };
            // Whoever has their address there by now can be somebody else, who has their id then as well.
            if came_as.as_ref().is_some_and(|id| *id != there.person_there) {
                return Ok(KnownAgain::SomebodyElse);
            }
            // A name that the app is not told there is no difference when it is told one here.
            let is_named = there.sign_in_name.is_none() || there.sign_in_name == *name;
            Ok(match called {
                Some(called) if *called == there.id && is_named => KnownAgain::Same,
                // As far as this organization itself has seen. That it was told of them through another one is not
                // looked at, by `told_at` neither: it would say who of the members here belongs to that one.
                _ if here.contains(member) => match (told_name, &there.sign_in_name) {
                    (Some(told), Some(name)) if told != name => KnownAgain::ToldAnotherName,
                    _ => KnownAgain::ToldAlready,
                },
                Some(_) => KnownAgain::Another,
                None => KnownAgain::NoneKept,
            })
        };
        let each = asked.iter().map(judge).collect::<Result<_>>()?;
        let no_ids_until = match self.keeps_no_ids(app).await? {
            Some(MoveRefused::ServedOthers(until)) => Some(until),
            _ => None,
        };
        let known = AllKnownAgain { each, no_ids_until };
        Ok((self, known))
    }

    /// How many of those who came from there it would not know again: of whoever can open the app `after` a plan, or
    /// can now, as if it were on. Where nobody has access to it these are all who came. None when it knows all, and for one that is open to other organizations, for which no ids are kept.
    pub(crate) async fn ids_missing(
        &mut self,
        app: AppId,
        after: Option<&[MembershipId]>,
        now: OffsetDateTime,
    ) -> Result<Option<IdsMissing>> {
        self.only_by_index().await?;
        let came: Vec<(Uuid, bool)> = sqlx::query_as(
            "SELECT m.id, EXISTS (SELECT FROM app_person_ids i
                    WHERE i.organization_id = $1 AND i.app_id = $2 AND i.person_id = m.person_id)
            FROM known_elsewhere k
            JOIN memberships m ON m.organization_id = k.organization_id AND m.id = k.membership_id
            WHERE k.organization_id = $1 AND k.place = 'authentik' AND m.ended_at IS NULL
                AND NOT EXISTS (SELECT FROM app_organizations
                    WHERE organization_id = $1 AND app_id = $2 AND served_organization_id <> $1)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        if came.is_empty() {
            return Ok(None);
        }
        let can_open: HashSet<Uuid> = match after {
            Some(after) => after.iter().map(|id| id.as_uuid()).collect(),
            None => {
                let ids: Vec<Uuid> = came.iter().map(|(id, _)| *id).collect();
                self.who_opens(app, &ids, now).await?
            }
        };
        let before_access = can_open.is_empty()
            && match after {
                Some(_) => true,
                None => !self.somebody_has(app).await?,
            };
        let came: Vec<_> = came
            .into_iter()
            .filter(|(id, _)| before_access || can_open.contains(id))
            .collect();
        let lack = came.iter().filter(|(_, is_kept)| !is_kept);
        let lack: Vec<Uuid> = lack.map(|(id, _)| *id).collect();
        let told = self.told_here(app, &lack).await?.len();
        let ids = IdsMissing {
            missing: lack.len() - told,
            told,
            of: came.len(),
            before_access,
            not_before: self.closed_lately(Some(app)).await?.remove(&app.as_uuid()),
        };
        Ok(Some(ids).filter(|ids| ids.is_something()))
    }

    /// Whether anybody who is here has access to the app, by themselves or in a group.
    async fn somebody_has(&mut self, app: AppId) -> Result<bool> {
        let some = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM access a
                LEFT JOIN group_members g ON g.organization_id = a.organization_id AND g.group_id = a.group_id
                JOIN memberships m ON m.organization_id = a.organization_id
                    AND m.id = coalesce(a.membership_id, g.membership_id)
                WHERE a.organization_id = $1 AND a.app_id = $2 AND m.ended_at IS NULL)",
        );
        let some = some.bind(self.organization()).bind(app.as_uuid());
        Ok(some.fetch_one(self.connection()).await?)
    }

    /// Whether an app gets a secret, which is what it is switched with, by whichever way it is given one. Where it
    /// would know nobody again it does not, unless that is right `without_ids`.
    pub(crate) async fn ids_for_a_secret(
        &mut self,
        app: &App,
        asked: &ForSecret<'_>,
    ) -> Result<Option<IdsMissing>> {
        let ids = self.ids_missing(app.id, asked.after, asked.now).await?;
        match ids {
            Some(ids) if ids.is_to_be_put_right() && !asked.without_ids => {
                Err(Failure::IdsNotKept(app_named(app), ids).into())
            }
            _ => Ok(ids),
        }
    }

    /// Whether somebody is here who came from another login server.
    pub(crate) async fn some_came(&mut self) -> Result<bool> {
        let some = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM known_elsewhere k
                JOIN memberships m ON m.organization_id = k.organization_id AND m.id = k.membership_id
                WHERE k.organization_id = $1 AND k.place = 'authentik' AND m.ended_at IS NULL)",
        );
        let some = some.bind(self.organization());
        Ok(some.fetch_one(self.connection()).await?)
    }

    /// Those of them that are new, when all of them can be kept. Otherwise the first who cannot, and why.
    async fn ids_to_keep<'a>(
        &mut self,
        app: AppId,
        known: &'a BTreeMap<String, IdAtApp>,
    ) -> Result<Result<Vec<ToKeep<'a>>, (String, MoveRefused)>> {
        let all = self.ids_judged(app, known, true).await?;
        let new = all.into_iter().filter_map(|(who, one)| match one {
            Ok(new) => new.map(Ok),
            Err(refused) => Some(Err((who.to_owned(), refused))),
        });
        Ok(new.collect())
    }

    /// Of each whether their id can be kept, and None of whoever has it already. With `holds` nobody of them begins
    /// a sign-in to an app until this is done.
    async fn ids_judged<'a>(
        &mut self,
        app: AppId,
        known: &'a BTreeMap<String, IdAtApp>,
        holds: bool,
    ) -> Result<Vec<(&'a str, Judged<'a>)>> {
        self.only_by_index().await?;
        let ids: Vec<&str> = known.keys().map(String::as_str).collect();
        let mut came = self.came(&ids).await?;
        let members: Vec<Uuid> = came.values().map(|one| one.membership.as_uuid()).collect();
        let people: Vec<Uuid> = came.values().map(|one| one.person.as_uuid()).collect();
        if holds {
            // A sign-in that began is seen below.
            self.hold_members(came.values().map(|one| one.membership))
                .await?;
        }
        let opened = self.told_here(app, &members).await?;
        // Whom the app would take for whom: by an id that is kept, or by the one that all apps are told.
        // Without regard to capitals, as the table has it.
        let folded: Vec<String> = known
            .values()
            .map(|id| id.called.to_ascii_lowercase())
            .collect();
        let ours = folded.iter().filter_map(|called| {
            let one = Uuid::parse_str(called).ok()?;
            (one.to_string() == *called).then_some(one)
        });
        let ours: Vec<Uuid> = ours.collect();
        // Those who are called by the id that all apps are told keep it in any case.
        let taken: Vec<(String, Uuid, bool, bool)> = sqlx::query_as(
            "SELECT called, person_id, true, told_at IS NOT NULL FROM app_person_ids
                WHERE organization_id = $1 AND app_id = $2 AND folded = ANY($3)
            UNION SELECT called, person_id, true, told_at IS NOT NULL FROM app_person_ids
                WHERE organization_id = $1 AND app_id = $2 AND person_id = ANY($4)
            UNION ALL SELECT subject::text, person_id, false, true FROM subjects
                WHERE organization_id = $1 AND subject = ANY($5)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(&folded)
        .bind(&people)
        .bind(&ours)
        .fetch_all(self.connection())
        .await?;
        let mut whose: HashMap<String, (Uuid, bool)> = HashMap::new();
        let mut has: HashMap<Uuid, (&str, bool)> = HashMap::new();
        for (called, person, is_kept, is_told) in &taken {
            whose.insert(called.to_ascii_lowercase(), (*person, *is_kept));
            if *is_kept {
                has.insert(*person, (called, *is_told));
            }
        }
        // Of two in this list who want the same id, the first has it.
        let mut wanted: HashMap<String, Uuid> = HashMap::new();
        let mut wants: BTreeMap<Uuid, Option<Uuid>> = BTreeMap::new();
        let mut judge = |id_there: &str, at_app: &'a IdAtApp| -> Judged<'a> {
            let called = &at_app.called;
            if !can_be_called(called) {
                return Err(MoveRefused::IdInvalid);
            }
            let one = came.remove(id_there).ok_or(MoveRefused::Nobody)?;
            let person = one.person.as_uuid();
            let has = has.get(&person);
            if has.is_some_and(|(kept, _)| kept == called) {
                return Ok(None);
            }
            let called = called.to_ascii_lowercase();
            let holder = whose.get(&called).filter(|(holder, _)| *holder != person);
            let first = *wanted.entry(called).or_insert(person);
            if first != person || holder.is_some_and(|(_, is_kept)| !is_kept) {
                return Err(MoveRefused::IdTaken);
            }
            // The app is told the one that is kept, whatever is given here. It comes first: to add the app anew does
            // not change that one.
            if at_app
                .login
                .as_ref()
                .is_some_and(|login| *login != one.login)
            {
                return Err(MoveRefused::OtherLogin);
            }
            if has.is_some_and(|(_, is_told)| *is_told) {
                return Err(MoveRefused::HasAnother);
            }
            if has.is_none() && opened.contains(&one.membership.as_uuid()) {
                return Err(MoveRefused::OpenedAlready);
            }
            wants.insert(person, holder.map(|(holder, _)| *holder));
            Ok(Some(ToKeep {
                came: one,
                at_app,
                puts_right: has.is_some(),
                goes_with_others: false,
            }))
        };
        let all = known.iter();
        let mut all: Vec<_> = all
            .map(|(who, at_app)| (who.as_str(), judge(who, at_app)))
            .collect();
        let in_vain = who_waits_in_vain(&wants);
        let waits = wants.iter();
        let waits = waits.filter_map(|(one, holder)| Some([*one, (*holder)?]));
        let together: HashSet<Uuid> = waits.flatten().collect();
        for (_, one) in &mut all {
            let Ok(Some(to_keep)) = one else { continue };
            let person = to_keep.came.person.as_uuid();
            if in_vain.contains(&person) {
                *one = Err(MoveRefused::IdTaken);
            } else {
                to_keep.goes_with_others = together.contains(&person);
            }
        }
        Ok(all)
    }
}

impl Tx<AsPerson> {
    async fn bring_password(
        &mut self,
        password: &ComesPassword,
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO passwords (person_id, hash, changed_at, unused_until) VALUES ($1, $2, $3, $4)",
        )
        .bind(self.person())
        .bind(password.hash.as_str())
        .bind(password.since)
        .bind(password.unused_until)
        .execute(self.connection())
        .await?;
        if let Beside::Digits { id, sealed } = &password.beside {
            sqlx::query(
                "INSERT INTO second_steps (id, person_id, kind, sealed, created_at, confirmed_at)
                VALUES ($1, $2, 'totp', $3, $4, $4)",
            )
            .bind(id)
            .bind(self.person())
            .bind(sealed)
            .bind(now)
            .execute(self.connection())
            .await?;
        }
        Ok(())
    }

    /// Behind [`hold`]. False when there was none and is none, or when they came in the meantime.
    async fn replace_brought_password(
        &mut self,
        password: Option<&ComesPassword>,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let waits: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT FROM known_elsewhere WHERE person_id = $1 AND came_at IS NOT NULL)",
        )
        .bind(self.person())
        .fetch_one(self.connection())
        .await?;
        if !waits {
            return Ok(false);
        }
        let mut gone_too = 0;
        for all in ["passwords", "second_steps"] {
            let gone = format!("DELETE FROM {all} WHERE person_id = $1");
            let gone = sqlx::query(AssertSqlSafe(gone)).bind(self.person());
            gone_too += gone.execute(self.connection()).await?.rows_affected();
        }
        if let Some(password) = password {
            self.bring_password(password, now).await?;
        } else if gone_too == 0 {
            return Ok(false);
        }
        self.next_means_version().await?;
        Ok(true)
    }

    /// False when it was used in the meantime, or when it is all that lets the last owner in.
    async fn end_unused_password(mut self) -> Result<(Self, bool)> {
        let person = PersonId::from_uuid(self.person());
        self.only_by_index().await?;
        // All in one order, and each before the person, as with whatever else ends something of theirs.
        let mut places: Vec<(Uuid, Uuid, Called, bool, bool)> = sqlx::query_as(
            "SELECT m.organization_id, m.id, m.name::text,
                m.ended_at IS NULL AND EXISTS (SELECT FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                        AND r.app_id IS NULL AND r.key = 'owner'),
                EXISTS (SELECT FROM known_elsewhere k
                    WHERE k.organization_id = m.organization_id AND k.membership_id = m.id AND k.was_made)
            FROM memberships m WHERE m.person_id = $1",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        // Not by Postgres, which would go through all memberships in this order.
        places.sort_by_key(|(organization, ..)| *organization);
        for (organization, _, _, is_owner, _) in &places {
            if *is_owner {
                let mut there = self
                    .in_organization(OrganizationId::from_uuid(*organization))
                    .await?;
                there.hold().await?;
                self = there.as_person(person).await?;
            }
        }
        hold(person).fetch_optional(self.connection()).await?;
        // It is found by whose it is. By the day as well, Postgres could go through all that are over.
        let is_over: Option<Option<bool>> =
            sqlx::query_scalar("SELECT unused_until < now() FROM passwords WHERE person_id = $1")
                .bind(self.person())
                .fetch_optional(self.connection())
                .await?;
        if is_over.flatten() != Some(true) {
            return Ok((self, false));
        }
        for (organization, membership, _, is_owner, _) in &places {
            if *is_owner {
                let mut there = self
                    .in_organization(OrganizationId::from_uuid(*organization))
                    .await?;
                let owner = MembershipId::from_uuid(*membership);
                let is_needed = there.keeps_unused_password(owner).await?;
                self = there.as_person(person).await?;
                if is_needed {
                    return Ok((self, false));
                }
            }
        }
        // They may have used it since it was looked at, and then it is theirs.
        let ended =
            sqlx::query("DELETE FROM passwords WHERE person_id = $1 AND unused_until < now()")
                .bind(self.person())
                .execute(self.connection())
                .await?;
        if ended.rows_affected() == 0 {
            return Ok((self, false));
        }
        self.next_means_version().await?;
        for (organization, membership, Called(name), _, is_from_there) in places {
            if is_from_there {
                let mut there = self
                    .in_organization(OrganizationId::from_uuid(organization))
                    .await?;
                let member = Named {
                    id: MembershipId::from_uuid(membership),
                    name,
                };
                let event = Event::BroughtPasswordEnded { member };
                there.record(Actor::System, &event).await?;
                self = there.as_person(person).await?;
            }
        }
        Ok((self, true))
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, side) = (walk.store, walk.by, walk.side);
    let now = OffsetDateTime::now_utc();
    walk.prepare(tests::becomes(side, side.admin.membership, "owner"))
        .await;
    let new = tests::new_move();
    let asked = store.ask_for_move(side.organization, &new, now);
    asked.await.unwrap();
    let agreed = store.agree_to_move(by, new.id, new.print, now).await;
    walk.did("agree_to_move", agreed).await;
}

#[cfg(test)]
pub(crate) mod tests {
    use hallkeep_core::{
        Acting, FIRST_LINK_LASTS, Failure, Holder, JobId, JustShown, LINK_LASTS, Management, Means,
        NewKey, NewMeans, OfferId, OpeningFilter, Organizations, Page, RecoverWith, Sessions,
        SignedInBy, StartedBy, ToldThere, UNUSED_PASSWORD_LASTS, decide_key,
    };
    use sqlx::Executor;
    use time::Duration;

    use super::*;
    use crate::manage::tests::inside;
    use crate::testing::{Fixture, Member, Side};

    const PRINT: [u8; 32] = [5; 32];
    const NEW: &str = "new@example.com";

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    pub(super) fn new_move() -> NewMove {
        NewMove {
            id: MoveId::new(),
            print: PRINT,
            shown: r#"{"people": 1}"#.to_owned(),
        }
    }

    /// Nothing but this role inside Hallkeep, straight into the tables.
    pub(crate) fn becomes(side: &Side, member: MembershipId, role: &str) -> String {
        format!(
            "DELETE FROM membership_roles WHERE membership_id = '{member}';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT organization_id, '{member}', id FROM roles
                WHERE organization_id = '{}' AND app_id IS NULL AND key = '{role}'",
            side.organization
        )
    }

    pub(crate) fn password(hash: &str, beside: Beside) -> Option<ComesPassword> {
        Some(ComesPassword {
            hash: hash.to_owned().into(),
            since: now() - Duration::days(400),
            unused_until: now() + UNUSED_PASSWORD_LASTS,
            beside,
        })
    }

    /// What the app is told there of whoever has their address.
    fn asked(person: MembershipId, there: &str, id: &str, name: Option<&str>) -> AskedAgain {
        AskedAgain {
            person,
            there: Some(ToldThere {
                person_there: there.to_owned(),
                id: id.to_owned(),
                sign_in_name: name.map(ToOwned::to_owned),
            }),
        }
    }

    pub(crate) fn comes(id_there: &str, address: &str) -> Comes {
        Comes {
            person: PersonId::new(),
            id_there: id_there.to_owned(),
            name_there: format!("{id_there} there"),
            name: "Robin Lee".to_owned(),
            address: address.to_owned(),
            password: password("theirs", Beside::Nothing),
        }
    }

    fn over(state: ApprovalState) -> Error {
        ApprovalFailure::NoLongerWaits(state).into()
    }

    /// Two organizations of which nobody came from anywhere, and an owner's yes in the first.
    pub(crate) struct Moving {
        pub(crate) fixture: Fixture,
        by: (MoveId, [u8; 32]),
    }

    /// Who has which id at an app, with the name that [`comes`] gives them there when it is told.
    fn at_app(known: &[(&str, &str)], tells_name: bool) -> BTreeMap<String, IdAtApp> {
        let known = known.iter().map(|(id, called)| {
            let one = IdAtApp {
                called: called.to_string(),
                login: tells_name.then(|| format!("{id} there")),
            };
            (id.to_string(), one)
        });
        known.collect()
    }

    impl Moving {
        pub(crate) async fn begin() -> Self {
            let fixture = Fixture::create().await;
            let a = &fixture.a;
            let nobody = "DELETE FROM app_person_ids; DELETE FROM known_elsewhere;
                DELETE FROM saml_connections; DELETE FROM provisioning;";
            let owner = becomes(a, a.admin.membership, "owner");
            fixture.database.run(format!("{nobody} {owner}")).await;
            for (member, address) in [
                (&a.member, "member-a@example.com"),
                (&a.shared, "shared@example.com"),
            ] {
                fixture.joined_with(member.membership, address).await;
            }
            let new = new_move();
            let store = &fixture.store;
            let asked = store.ask_for_move(a.organization, &new, now());
            asked.await.unwrap();
            let owner = inside(store, a, &a.admin).await;
            let agreed = store.agree_to_move(&owner, new.id, new.print, now());
            agreed.await.unwrap();
            let by = (new.id, new.print);
            Self { fixture, by }
        }

        pub(crate) async fn bring(&self, who: &Comes) -> Result<Brought, MoveRefused> {
            let to = self.fixture.a.organization;
            let brought = self.fixture.store.bring(to, self.by, who, now());
            brought.await.unwrap()
        }

        /// The member is somebody who came.
        pub(crate) async fn came(&self, member: &Member, id_there: &str) {
            let address =
                "SELECT address FROM person_emails WHERE verified_at IS NOT NULL AND person_id";
            let address = format!("{address} = '{}'", member.person.as_uuid());
            let address = self.fixture.database.value(&address).await;
            let brought = self.bring(&comes(id_there, &address)).await;
            assert_eq!(brought, Ok(Brought::WasHere(member.membership)));
        }

        async fn keep(
            &self,
            known: &[(&str, &str)],
            tells_name: bool,
        ) -> Result<(), (Option<String>, MoveRefused)> {
            let a = &self.fixture.a;
            let (known, app) = (at_app(known, tells_name), Ref::Id(a.app));
            let store = &self.fixture.store;
            let looked = store.look_at_app_person_ids(a.organization, &app, &known);
            let looked = looked.await.unwrap().unwrap();
            let kept = store.keep_app_person_ids(a.organization, self.by, &app, &known, now());
            let kept = kept.await.unwrap();
            // The look says of everybody what keeping them says of the first.
            match (&looked, &kept) {
                (Ok(looked), Ok(())) => assert_eq!(looked.refused, BTreeMap::new()),
                (Ok(looked), Err((Some(who), why))) => {
                    assert_eq!(looked.refused.first_key_value(), Some((who, why)));
                }
                (Ok(_), Err((None, why))) => {
                    assert!(matches!(why, MoveRefused::NotAgreed | MoveRefused::Changed));
                }
                (Err(looked), kept) => assert_eq!(*kept, Err((None, *looked))),
            }
            kept
        }

        /// What the page is told of them before anybody says yes.
        async fn meets(&self, who: &[&Comes]) -> Vec<Option<Meets>> {
            let asked = who.iter().map(|one| AskedAbout {
                id_there: one.id_there.clone(),
                login: one.name_there.clone(),
                writes_login: false,
                address: one.address.clone(),
            });
            let asked: Vec<_> = asked.collect();
            let to = self.fixture.a.organization;
            let met = self.fixture.store.who_meets(to, &asked).await.unwrap();
            assert!(
                met.keys()
                    .all(|id| asked.iter().any(|one| one.id_there == *id))
            );
            asked
                .iter()
                .map(|one| met.get(&one.id_there).cloned())
                .collect()
        }

        async fn put_right(
            &self,
            by_now: &[(&str, &str)],
        ) -> Result<BTreeMap<String, MoveRefused>, MoveRefused> {
            let names = by_now.iter();
            let names = names.map(|(id, name)| (id.to_string(), name.to_string()));
            let (store, to) = (&self.fixture.store, self.fixture.a.organization);
            let names = names.collect();
            let put = store.put_names_right(to, self.by, &names, now());
            put.await.unwrap()
        }

        /// What everybody who came signed in as there, as it is kept.
        async fn names(&self) -> String {
            let names = "SELECT string_agg(id_there || ' ' || name_there, ', ' ORDER BY id_there)
                FROM known_elsewhere";
            self.fixture.database.value(names).await
        }

        /// The sign-in name that an app is told.
        async fn told_at(&self, who: &Member, app: Option<AppId>) -> Option<String> {
            let of = self.fixture.a.organization;
            let profile = self
                .fixture
                .store
                .as_person(who.person, |mut tx| async move {
                    let profile = tx.profile(of, app, Some(of)).await?;
                    Ok((tx, profile))
                });
            profile.await.unwrap().name_there
        }

        async fn told(&self, who: &Member) -> Option<String> {
            self.told_at(who, Some(self.fixture.a.app)).await
        }

        /// Whether it is kept that an app heard of them.
        async fn was_told(&self, id_there: &str) -> String {
            let told = format!(
                "SELECT i.told_at IS NOT NULL FROM app_person_ids i
                JOIN known_elsewhere k USING (organization_id, person_id) WHERE k.id_there = '{id_there}'"
            );
            self.fixture.database.value(told).await
        }

        async fn count(&self, from: &str) -> String {
            let database = &self.fixture.database;
            database.value(format!("SELECT count(*) FROM {from}")).await
        }

        /// As if no app had been told of anybody.
        async fn no_app_was_told(&self) {
            let none =
                "SET session_replication_role = replica; UPDATE app_person_ids SET told_at = NULL";
            self.fixture.database.run(none).await;
        }

        /// Nobody opened the app yet.
        /// The app, offered to the other organization.
        async fn offers(&self) -> OfferId {
            let (a, b) = (&self.fixture.a, &self.fixture.b);
            let by = Acting::operator(a.organization);
            let app = Ref::Id(a.app);
            let store = &self.fixture.store;
            let offered = store
                .offer_app(&by, &app, b.organization, None, now())
                .await;
            offered.unwrap().into_inner().id
        }

        /// As the page has it, and as whoever checks is told.
        async fn until(&self) -> Option<OffsetDateTime> {
            let (store, a) = (&self.fixture.store, &self.fixture.a);
            let until = store.no_ids_until(a.organization).await.unwrap();
            let by = Acting::operator(a.organization);
            let known = store.known_again(&by, &Ref::Id(a.app), &[]).await.unwrap();
            let until: Vec<_> = until.into_values().flatten().collect();
            assert_eq!(until, Vec::from_iter(known.no_ids_until));
            known.no_ids_until
        }

        async fn closed_ago(&self, minutes: i64) {
            let ago = format!(
                "SET session_replication_role = replica; UPDATE audit_log
                SET at = now() - interval '{minutes} minutes' WHERE kind = 'app_closed_to'"
            );
            self.fixture.database.run(ago).await;
        }

        async fn nobody_opened_it(&self) {
            let none = "SET session_replication_role = replica; DELETE FROM last_opened;
                DELETE FROM auth_codes; DELETE FROM refresh_tokens; DELETE FROM front_sessions;
                DELETE FROM app_sessions";
            self.fixture.database.run(none).await;
        }
    }

    /// Refusal: only an owner says yes, in person and just signed in, once, and to what they were shown.
    #[tokio::test]
    async fn only_an_owner_in_person_says_yes_to_a_move() {
        let fixture = Fixture::create().await;
        let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
        let new = new_move();
        let asked = store.ask_for_move(a.organization, &new, now());
        asked.await.unwrap();
        let agree = async |by: &Acting, print, at| store.agree_to_move(by, new.id, print, at).await;

        let admin = inside(store, a, &a.admin).await;
        let above = Error::from(NotAllowed::AboveOwnRole);
        assert_eq!(agree(&admin, PRINT, now()).await, Err(above.clone()));
        assert_eq!(store.move_shown(&admin, new.id, now()).await, Err(above));
        let member = inside(store, a, &a.member).await;
        let not = Error::from(NotAllowed::Permission);
        assert_eq!(agree(&member, PRINT, now()).await, Err(not.clone()));

        for side in [a, b] {
            database
                .run(becomes(side, side.admin.membership, "owner"))
                .await;
        }
        let key = NewKey {
            agent: "owners-agent".to_owned(),
            role: Some(Role::Owner),
            read_only: false,
            apps: None,
            expires_at: now() + Duration::DAY,
            hash: [9; 32],
            may_end_sooner: true,
        };
        let operator = Acting::operator(a.organization);
        store.add_key(&operator, &key, None, now()).await.unwrap();
        let agent = decide_key(store, [9; 32], now()).await.unwrap().unwrap();
        for nobody in [&operator, &agent] {
            let refused = Error::from(ApprovalFailure::ForPeople);
            assert_eq!(agree(nobody, PRINT, now()).await, Err(refused));
        }
        // That of another organization is not there.
        let other = inside(store, b, &b.admin).await;
        assert_eq!(
            agree(&other, PRINT, now()).await,
            Err(missing(Thing::Approval))
        );

        let owner = inside(store, a, &a.admin).await;
        let page = store.move_shown(&owner, new.id, now()).await.unwrap();
        assert_eq!(page.rules, hallkeep_core::Rules::default());
        let (shown, lately) = (page.of, page.lately);
        assert_eq!(
            (shown.print, shown.agreed.clone(), lately),
            (PRINT, None, Ok(()))
        );
        // The same for whoever brings it at the machine, in this organization and for its day.
        let kept = |to, at| store.move_kept(to, new.id, at);
        assert_eq!(kept(a.organization, now()).await, Ok(Some(shown)));
        assert_eq!(kept(b.organization, now()).await, Ok(None));
        assert_eq!(kept(a.organization, now() + MOVE_LASTS).await, Ok(None));
        assert_eq!(
            agree(&owner, [6; 32], now()).await,
            Err(over(ApprovalState::Outdated))
        );
        let late = now() + MOVE_LASTS;
        assert_eq!(
            agree(&owner, PRINT, late).await,
            Err(missing(Thing::Approval))
        );
        let proven = |ago: &str| {
            format!(
                "SET session_replication_role = replica;
                UPDATE session_proofs SET proven_at = now() - interval '{ago}'"
            )
        };
        database.run(proven("16 minutes")).await;
        let again = Error::from(ApprovalFailure::SignInAgain);
        assert_eq!(agree(&owner, PRINT, now()).await, Err(again));
        database.run(proven("1 minute")).await;

        // Until then nobody comes.
        let who = comes("7", NEW);
        let bring = async |print| {
            let brought = store
                .bring(a.organization, (new.id, print), &who, now())
                .await;
            brought.unwrap()
        };
        assert_eq!(bring(PRINT).await, Err(MoveRefused::NotAgreed));
        assert_eq!(agree(&owner, PRINT, now()).await, Ok(()));
        assert_eq!(
            agree(&owner, PRINT, now()).await,
            Err(over(ApprovalState::Approved))
        );
        let shown = store.move_shown(&owner, new.id, now()).await.unwrap();
        assert_eq!(shown.of.agreed.unwrap().0.id, a.admin.membership);

        // It counts for nothing else, for nobody else, no longer than what was shown is kept, and while whoever gave it is an owner.
        assert_eq!(bring([6; 32]).await, Err(MoveRefused::Changed));
        let elsewhere = store
            .bring(b.organization, (new.id, PRINT), &who, now())
            .await;
        assert_eq!(elsewhere, Ok(Err(MoveRefused::NotAgreed)));
        let late = now() + MOVE_LASTS + Duration::MINUTE;
        let late = store
            .bring(a.organization, (new.id, PRINT), &who, late)
            .await;
        assert_eq!(late, Ok(Err(MoveRefused::NotAgreed)));
        database.run(becomes(a, a.admin.membership, "admin")).await;
        assert_eq!(bring(PRINT).await, Err(MoveRefused::NotAgreed));
        database.run(becomes(a, a.admin.membership, "owner")).await;
        assert!(matches!(bring(PRINT).await, Ok(Brought::New(_))));
    }

    #[tokio::test]
    async fn whoever_is_brought_signs_in_with_what_they_had_there() {
        let moving = Moving::begin().await;
        let (store, database) = (&moving.fixture.store, &moving.fixture.database);
        let organization = moving.fixture.a.organization;
        let mut who = comes("7", NEW);
        let digits = |sealed: u8| Beside::Digits {
            id: Uuid::now_v7(),
            sealed: vec![sealed],
        };
        who.password = password("theirs", digits(1));
        let Ok(Brought::New(member)) = moving.bring(&who).await else {
            panic!("they are new");
        };
        let kept = async || store.password_of("New@example.com").await.unwrap();
        let first = kept().await;
        assert_eq!(
            (first.person, first.hash.as_deref()),
            (Some(who.person), Some("theirs"))
        );
        let step = async || {
            store
                .totp(who.person)
                .await
                .unwrap()
                .map(|step| step.sealed)
        };
        assert_eq!(step().await, Some(vec![1]));
        assert_eq!(
            store.who_came(organization, "7").await,
            Ok(Some(who.person))
        );
        let known = "SELECT concat_ws(' ', m.name, m.address, m.address_said, k.name_there, k.was_made,
                k.came_at IS NULL, (SELECT count(*) FROM membership_roles h WHERE h.membership_id = m.id))
            FROM memberships m JOIN known_elsewhere k ON k.membership_id = m.id";
        let known = format!("{known} WHERE m.id = '{member}'");
        let is = "Robin Lee new@example.com f 7 there t t 0";
        assert_eq!(database.value(&known).await, is);
        let log = async || {
            let log =
                "SELECT concat_ws(' ', count(*), max(actor), max(details ->> 'with_password'))
                FROM audit_log WHERE kind = 'member_brought'";
            database.value(log).await
        };
        assert_eq!(log().await, "1 operator true");
        // Neither what they sign in with nor its key is in it.
        assert_eq!(
            moving
                .count("audit_log WHERE details::text LIKE '%theirs%'")
                .await,
            "0"
        );

        // Once more. What is sealed cannot be compared, so it is taken anew, and there is one of each.
        assert_eq!(moving.bring(&who).await, Ok(Brought::Again(member)));
        assert_eq!(kept().await.hash.as_deref(), Some("theirs"));
        assert_eq!(step().await, Some(vec![1]));
        assert_eq!(log().await, "2 operator true");
        // They chose another one there since. The old one opens nothing, nor is anybody halfway in with it.
        who.password = password("newer", digits(2));
        assert_eq!(moving.bring(&who).await, Ok(Brought::Again(member)));
        let second = kept().await;
        assert_eq!(second.hash.as_deref(), Some("newer"));
        assert_ne!(second.version, first.version);
        assert_eq!(step().await, Some(vec![2]));
        // None comes that was not enough there by itself, and the one from before goes too.
        who.password = password("alone", Beside::Other);
        assert_eq!(moving.bring(&who).await, Ok(Brought::Again(member)));
        assert_eq!((kept().await.hash, step().await), (None, None));
        // They come by a letter then.
        let started = StartedBy {
            organization,
            membership: member,
            unless_come: false,
        };
        let to = store.to_recover(None, Some(started), JobId::new(), now());
        let to = to.await.unwrap().unwrap();
        assert_eq!((to.address.as_str(), to.lasts), (NEW, FIRST_LINK_LASTS));
        who.password = password("newest", Beside::Nothing);
        assert_eq!(moving.bring(&who).await, Ok(Brought::Again(member)));

        // Since they signed in here, all that they have is theirs.
        for (version, gets_in) in [(first.version, false), (kept().await.version, true)] {
            let shown = JustShown::new(SignedInBy::Password, version);
            let begun = store.start_session(who.person, shown, [44; 32], now());
            assert_eq!(begun.await.unwrap().is_ok(), gets_in);
        }
        for password in [None, password("from there", Beside::Nothing)] {
            who.password = password;
            assert_eq!(moving.bring(&who).await, Ok(Brought::Again(member)));
            assert_eq!(kept().await.hash.as_deref(), Some("newest"));
        }
        assert_eq!(log().await.split(' ').next(), Some("5"));
    }

    /// Refusal: whoever chose a password here by a letter keeps it, also before they first sign in with it.
    #[tokio::test]
    async fn no_later_run_takes_what_somebody_chose_here() {
        let moving = Moving::begin().await;
        let store = &moving.fixture.store;
        let organization = moving.fixture.a.organization;
        let mut who = comes("7", NEW);
        who.password = None;
        let Ok(Brought::New(membership)) = moving.bring(&who).await else {
            panic!("they are new");
        };
        let started = StartedBy {
            organization,
            membership,
            unless_come: false,
        };
        let to = store.to_recover(None, Some(started), JobId::new(), now());
        let to = to.await.unwrap().unwrap();
        let link = [7; 32];
        let kept = store.add_link_to_send(link, &to, Some(organization), JobId::new(), now());
        assert_eq!(kept.await, Ok(true));
        let recovery = RecoverWith {
            link,
            browser: [8; 32],
            person: who.person,
            means: NewMeans::Password("chosen here".to_owned()),
            keeps_old: Some(true),
            letter: None,
        };
        let recovered = store.recover(&recovery, now() + Duration::days(5)).await;
        assert!(matches!(recovered, Ok(Some(_))), "{recovered:?}");
        for password in [password("from there", Beside::Nothing), None] {
            who.password = password;
            assert_eq!(moving.bring(&who).await, Ok(Brought::Again(membership)));
            let kept = store.password_of(NEW).await.unwrap().hash;
            assert_eq!(kept.as_deref(), Some("chosen here"));
        }
        let to = store.to_recover(None, Some(started), JobId::new(), now());
        assert_eq!(to.await.unwrap().unwrap().lasts, LINK_LASTS);
    }

    /// Refusal: while somebody has not come, a password alone lets nobody in whom they ask for more by now there,
    /// and a second step of before does not either.
    #[tokio::test]
    async fn a_second_step_goes_with_what_is_there_by_now() {
        let moving = Moving::begin().await;
        let store = &moving.fixture.store;
        let digits = |sealed: u8| Beside::Digits {
            id: Uuid::now_v7(),
            sealed: vec![sealed],
        };
        for (n, (first, second, step)) in [
            (Beside::Nothing, digits(1), Some(vec![1])),
            (digits(1), digits(2), Some(vec![2])),
            (digits(1), Beside::Nothing, None),
        ]
        .into_iter()
        .enumerate()
        {
            let address = format!("new-{n}@example.com");
            let mut who = comes(&format!("7{n}"), &address);
            who.password = password("theirs", first);
            moving.bring(&who).await.unwrap();
            who.password = password("theirs", second);
            assert!(matches!(moving.bring(&who).await, Ok(Brought::Again(_))));
            let hash = store.password_of(&address).await.unwrap().hash;
            assert_eq!(hash.as_deref(), Some("theirs"));
            let has = store.totp(who.person).await.unwrap();
            assert_eq!(has.map(|has| has.sealed), step, "{n}");
        }
    }

    /// A password that nobody used in its time ends, and the log says so. An owner's stays while no other owner
    /// counts, and an owner counts by a password only once they have said that their address is theirs.
    #[tokio::test]
    async fn a_password_that_nobody_used_ends_unless_it_is_the_last_owners() {
        use hallkeep_core::Organizations;

        let moving = Moving::begin().await;
        let (fixture, a) = (&moving.fixture, &moving.fixture.a);
        let (store, database) = (&fixture.store, &fixture.database);
        let mut brought = Vec::new();
        for n in 0..3 {
            let who = comes(&format!("7{n}"), &format!("new-{n}@example.com"));
            let Ok(Brought::New(member)) = moving.bring(&who).await else {
                panic!("nobody is there yet");
            };
            brought.push((who.person, member));
        }
        let owner = inside(store, a, &a.admin).await;
        for (_, member) in &brought[..2] {
            let given = store.give_role(&owner, *member, Role::Owner).await;
            given.unwrap();
        }
        let rules =
            r#"UPDATE organizations SET rules = '{"methods": ["password"], "second_step": false}'"#;
        database.run(rules).await;
        let gone = "SET session_replication_role = replica; DELETE FROM membership_roles";
        let gone = format!("{gone} WHERE membership_id = '{}'", a.admin.membership);
        database.run(gone).await;
        let over = "UPDATE passwords SET unused_until = now() - interval '1 second'
            WHERE unused_until IS NOT NULL";
        database.run(over).await;
        let left = async || {
            let left = "SELECT count(*) FROM passwords WHERE unused_until IS NOT NULL";
            let told = "SELECT count(*) FROM audit_log WHERE kind = 'brought_password_ended'
                AND actor = 'system' AND organization_id IS NOT NULL";
            (database.value(left).await, database.value(told).await)
        };
        let is = |left: &str, told: &str| (left.to_owned(), told.to_owned());
        // An owner who reads who comes next is told of just those whose password stays.
        let named = async || {
            let named = store.owners_who_wait(a.organization).await.unwrap();
            let named = named.into_iter().map(|one| one.address);
            named.collect::<Vec<_>>()
        };
        let whose_stays = async || {
            let whose = "SELECT coalesce(string_agg(m.address::text, ' ' ORDER BY m.address), '')
                FROM passwords p JOIN memberships m USING (person_id) WHERE p.unused_until IS NOT NULL";
            let whose = database.value(whose).await;
            whose
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        // Neither owner has said that their address is theirs, so neither counts for the other and both
        // stay, however often it is looked at.
        for _ in 0..2 {
            let named = named().await;
            store.remove_expired().await.unwrap();
            assert_eq!(left().await, is("2", "1"));
            assert_eq!(named, whose_stays().await);
        }
        // One of them says so, and counts: the other's ends, and theirs is the one that stays.
        let said = format!(
            "SET session_replication_role = replica; UPDATE memberships SET address_said = true
            WHERE id = '{}'",
            brought[0].1
        );
        database.run(said).await;
        let before = named().await;
        store.remove_expired().await.unwrap();
        assert_eq!(left().await, is("1", "2"));
        assert_eq!(before, whose_stays().await);
        let stays = "SELECT person_id FROM passwords WHERE unused_until IS NOT NULL";
        let stays: Uuid = database.value(stays).await.parse().unwrap();
        assert_eq!(stays, brought[0].0.as_uuid());
        // It goes on being good, or it would be no way in.
        let address =
            format!("SELECT address::text FROM person_emails WHERE person_id = '{stays}'");
        let address = database.value(address).await;
        let hash = store.password_of(&address).await.unwrap().hash;
        assert!(hash.is_some());

        let another = becomes(a, a.member.membership, "owner");
        database.run(another).await;
        assert_eq!(named().await, Vec::<String>::new());
        store.remove_expired().await.unwrap();
        assert_eq!(left().await, is("0", "3"));
    }

    /// Refusal: whoever uses their password in the moment in which it would end keeps it.
    #[tokio::test]
    async fn a_password_that_is_used_as_it_ends_stays() {
        let moving = Moving::begin().await;
        let (store, database) = (&moving.fixture.store, &moving.fixture.database);
        let who = comes("7", NEW);
        assert!(matches!(moving.bring(&who).await, Ok(Brought::New(_))));
        let over = "UPDATE passwords SET unused_until = now() - interval '1 second'
            WHERE unused_until IS NOT NULL";
        database.run(over).await;
        let mut signs_in = database.superuser().await;
        let uses = "BEGIN; UPDATE passwords SET unused_until = NULL WHERE unused_until IS NOT NULL";
        sqlx::raw_sql(uses).execute(&mut signs_in).await.unwrap();
        let (ended, ()) = tokio::join!(store.end_unused_passwords(), async {
            database.until_one_waits().await;
            let done = sqlx::raw_sql("COMMIT").execute(&mut signs_in).await;
            done.unwrap();
        });
        assert_eq!(ended.unwrap(), 0);
        assert!(store.password_of(NEW).await.unwrap().hash.is_some());
        assert_eq!(
            moving
                .count("audit_log WHERE kind = 'brought_password_ended'")
                .await,
            "0"
        );
    }

    /// Postgres takes the tables for empty right after a move brought everybody. The ids are looked up one by one
    /// all the same, or the time is over before any is kept.
    #[tokio::test]
    async fn the_ids_of_many_are_kept_whatever_postgres_counted() {
        const MANY: usize = 1_000;
        let mut moving = Moving::begin().await;
        let organization = moving.fixture.a.organization;
        let came = format!(
            "SET session_replication_role = replica;
            CREATE TABLE public.n AS SELECT n, gen_random_uuid() AS p, gen_random_uuid() AS m
                FROM generate_series(1, {MANY}) n;
            INSERT INTO people (id, name) SELECT p, 'Robin' FROM public.n;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT m, '{organization}', p, 'Robin', 'p' || n || '@example.com' FROM public.n;
            INSERT INTO subjects (organization_id, person_id) SELECT '{organization}', p FROM public.n;
            INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there,
                name_there, was_made)
                SELECT '{organization}', m, p, 'authentik', n::text, 'name ' || n, true FROM public.n;
            DELETE FROM app_person_ids"
        );
        moving.fixture.database.run(came).await;
        moving.fixture.count_as(0, 0, 1).await;
        let known: Vec<_> = (1..=MANY)
            .map(|n| (n.to_string(), Uuid::now_v7().to_string()))
            .collect();
        let known: Vec<_> = known
            .iter()
            .map(|(id, called)| (id.as_str(), called.as_str()))
            .collect();
        let before = moving.fixture.all_read().await;
        assert_eq!(moving.keep(&known, false).await, Ok(()));
        let read = moving.fixture.all_read().await - before;
        assert_eq!(moving.count("app_person_ids").await, MANY.to_string());
        assert!(read < 100 * MANY, "{read}");

        // So it is when an owner is shown them, and with their names, more than go at once.
        let names = (1..=MANY).map(|n| (n.to_string(), format!("another {n}")));
        let names: BTreeMap<_, _> = names.collect();
        let asked = names.iter().map(|(id, login)| AskedAbout {
            id_there: id.clone(),
            login: login.clone(),
            writes_login: false,
            address: format!("p{id}@example.com"),
        });
        let asked: Vec<_> = asked.collect();
        let before = moving.fixture.all_read().await;
        let store = &moving.fixture.store;
        let met = store.who_meets(organization, &asked).await.unwrap();
        assert_eq!(met.len(), MANY);
        let put = store.put_names_right(organization, moving.by, &names, now());
        assert_eq!(put.await, Ok(Ok(BTreeMap::new())));
        assert_eq!(store.ids_kept(organization).await.unwrap().len(), MANY);
        let read = moving.fixture.all_read().await - before;
        let right = "known_elsewhere WHERE name_there = 'another ' || id_there";
        assert_eq!(moving.count(right).await, MANY.to_string());
        assert!(read < 200 * MANY, "{read}");
    }

    /// Refusal R41: what is kept after an app was closed to another organization is the same whether nobody opened it
    /// from there, somebody who belongs here too, or somebody who does not. It names nobody, and the one time that is
    /// said is that of the closing.
    #[tokio::test]
    async fn an_app_that_was_open_to_others_tells_nobody_who_opened_it_from_there() {
        for opens in ["nobody", "one of ours", "a stranger"] {
            let moving = Moving::begin().await;
            let (fixture, store) = (&moving.fixture, &moving.fixture.store);
            let (a, b, database) = (&fixture.a, &fixture.b, &fixture.database);
            for (member, id) in [(&a.member, "1"), (&a.shared, "2")] {
                moving.came(member, id).await;
            }
            moving.nobody_opened_it().await;
            let ids = [("1", "robin"), ("2", "kim")];
            let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
            let other = inside(store, b, &b.admin).await;
            let offer = moving.offers().await;
            store.accept_offer(&other, offer).await.unwrap();
            let who = match opens {
                "one of ours" => Some(&b.shared),
                "a stranger" => Some(&b.member),
                _ => None,
            };
            if let Some(who) = who {
                let access = format!(
                    "INSERT INTO access (id, organization_id, app_id, membership_id)
                    VALUES (gen_random_uuid(), '{}', '{}', '{}')",
                    b.organization, a.app, who.membership
                );
                database.run(access).await;
                let through = Some(b.organization);
                let opened = crate::oidc::tests::opened(store, a.app, who, through).await;
                assert_eq!(opened, Ok(hallkeep_core::CodeIssued::Issued), "{opens}");
            }
            assert_eq!(moving.until().await, None, "{opens}");
            // Whichever of the two closes it.
            if opens == "nobody" {
                store.close_app(&by, &app, b.organization).await.unwrap();
            } else {
                store.give_up_app(&other, a.app).await.unwrap();
            }
            for hours in [0, 23] {
                moving.closed_ago(hours * 60).await;
                let until = moving.until().await.unwrap();
                let left = until - OffsetDateTime::now_utc();
                let day = Duration::hours(24 - hours);
                assert!(left > day - Duration::minutes(1), "{opens}: {left}");
                assert!(left <= day + Duration::minutes(1), "{opens}: {left}");
                let kept = moving.keep(&ids, true).await;
                assert_eq!(
                    kept,
                    Err((None, MoveRefused::ServedOthers(until))),
                    "{opens}"
                );
                assert_eq!(moving.count("app_person_ids").await, "0", "{opens}");
            }
            // The sign-ins from there can still be kept by then, and say nothing of anybody either.
            moving.closed_ago(24 * 60 + 2).await;
            assert_eq!(moving.until().await, None, "{opens}");
            assert_eq!(moving.keep(&ids, true).await, Ok(()), "{opens}");
            assert_eq!(moving.count("app_person_ids").await, "2", "{opens}");
        }
    }

    /// What was open to nobody else holds nothing up: an offer that was taken back, also after an earlier closing, and
    /// an app that is closed to its own organization.
    #[tokio::test]
    async fn an_offer_that_was_taken_back_holds_no_ids_up() {
        let moving = Moving::begin().await;
        let (store, a, b) = (&moving.fixture.store, &moving.fixture.a, &moving.fixture.b);
        moving.came(&a.member, "1").await;
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        let other = inside(store, b, &b.admin).await;
        let closes = async |to| {
            store.close_app(&by, &app, to).await.unwrap();
        };
        moving.offers().await;
        closes(b.organization).await;
        assert_eq!(moving.until().await, None);

        // Accepted once it counts, and an offer after that makes the day no longer and no shorter.
        let offer = moving.offers().await;
        store.accept_offer(&other, offer).await.unwrap();
        closes(b.organization).await;
        moving.closed_ago(60).await;
        let until = moving.until().await;
        assert!(until.is_some());
        moving.offers().await;
        assert_eq!(moving.until().await, until);
        closes(b.organization).await;
        assert_eq!(moving.until().await, until);
        moving.closed_ago(24 * 60 + 2).await;
        moving.offers().await;
        closes(b.organization).await;
        assert_eq!(moving.until().await, None);

        // Nobody offered a customer anything, and it is one that the app was open to.
        let customer = crate::customers::tests::customer(a.app, 1);
        let made = hallkeep_core::Customers::make_customer(store, &by, &customer, None, now());
        made.await.unwrap();
        closes(customer.id).await;
        assert!(moving.until().await.is_some());
        moving.closed_ago(24 * 60 + 2).await;

        closes(a.organization).await;
        assert_eq!(moving.until().await, None);
        moving.nobody_opened_it().await;
        assert_eq!(moving.keep(&[("1", "robin")], true).await, Ok(()));
    }

    /// Refusal: an app that is here is held against the one there by what it has itself, and no other organization's
    /// app is taken for it. The address that Hallkeep gives a front check is no address of the app.
    #[tokio::test]
    async fn how_an_app_signs_people_in_is_said_of_ones_own_alone() {
        let moving = Moving::begin().await;
        let (fixture, a, b) = (&moving.fixture, &moving.fixture.a, &moving.fixture.b);
        let name = |of: &str| format!("SELECT name FROM apps WHERE id = '{of}'");
        let of_a = name(&a.app.as_uuid().to_string());
        let of_a = fixture.database.value(&of_a).await;
        let back = async |addresses: &str| {
            let set = format!(
                "SET session_replication_role = replica; UPDATE oidc_connections
                SET redirect_addresses = {addresses} WHERE app_id = '{}'",
                a.app.as_uuid()
            );
            fixture.database.run(set).await;
            let all = fixture.store.how_apps_sign_in(a.organization).await;
            let mut all = all.unwrap();
            let count = format!(
                "SELECT count(*) FROM apps WHERE organization_id = '{}'",
                a.organization.as_uuid()
            );
            assert_eq!(all.len().to_string(), fixture.database.value(&count).await);
            all.remove(&of_a).unwrap().by
        };
        let host = "SELECT host FROM front_checks WHERE app_id";
        let host = format!("{host} = '{}'", a.app.as_uuid());
        let host = fixture.database.value(&host).await;
        let own = hallkeep_core::back_address(&host);
        let wiki = "https://wiki.example.com/back".to_owned();
        let both = format!("ARRAY['{own}', '{wiki}']");
        assert_eq!(back(&both).await, SignsInBy::Oidc(vec![wiki]));
        let alone = format!("ARRAY['{own}']");
        assert_eq!(back(&alone).await, SignsInBy::FrontCheck(host));
        let gone = "SET session_replication_role = replica; DELETE FROM oidc_connections";
        fixture.database.run(gone).await;
        for of in [a, b] {
            let all = fixture.store.how_apps_sign_in(of.organization).await;
            assert!(all.unwrap().values().all(|one| one.by == SignsInBy::Saml));
        }
    }

    /// Refusal: an app is never said to know somebody again whom it would take for somebody else, and what can still
    /// be put right is not mixed up with what cannot. As each comes from here, it is told what was said.
    #[tokio::test]
    async fn an_app_is_said_to_know_again_only_whom_it_is_told_the_same_of() {
        let moving = Moving::begin().await;
        let (fixture, a, b) = (&moving.fixture, &moving.fixture.a, &moving.fixture.b);
        let (store, database) = (&fixture.store, &fixture.database);
        let by = Acting::operator(a.organization);
        for (member, id) in [(&a.member, "1"), (&a.shared, "2")] {
            moving.came(member, id).await;
        }
        moving.nobody_opened_it().await;
        let ask = async |who: MembershipId, id: &str, name: Option<&str>| {
            let there = if who == a.member.membership { "1" } else { "2" };
            let one = [asked(who, there, id, name)];
            let known = store.known_again(&by, &Ref::Id(a.app), &one).await;
            known.map(|known| known.each[0])
        };
        let (one, two) = (a.member.membership, a.shared.membership);
        assert_eq!(ask(one, "kim", None).await, Ok(KnownAgain::NoneKept));
        assert_eq!(moving.keep(&[("1", "kim")], true).await, Ok(()));
        assert_eq!(moving.keep(&[("2", "lee")], false).await, Ok(()));
        for (who, id, name, known) in [
            (one, "kim", Some("1 there"), KnownAgain::Same),
            (one, "kim", None, KnownAgain::Same),
            (one, "kim", Some("another"), KnownAgain::Another),
            (one, "Kim", Some("1 there"), KnownAgain::Another),
            (one, "lee", Some("1 there"), KnownAgain::Another),
            (two, "lee", None, KnownAgain::Same),
            // It is told no name from here, and was told one there.
            (two, "lee", Some("2 there"), KnownAgain::Another),
        ] {
            assert_eq!(ask(who, id, name).await, Ok(known), "{id} {name:?}");
        }
        // All of them in one answer, each in their place, and one of them twice.
        let all = [(two, "lee"), (one, "x"), (two, "x")];
        let there = |who| if who == one { "1" } else { "2" };
        let all = all.map(|(who, id)| asked(who, there(who), id, None));
        let known = store.known_again(&by, &Ref::Id(a.app), &all).await;
        assert_eq!(
            known.unwrap().each,
            [KnownAgain::Same, KnownAgain::Another, KnownAgain::Another]
        );

        // Somebody else there has the address of the first by now, and with it all that the app knows them by.
        let by_now = [asked(one, "3", "kim", None)];
        let known = store.known_again(&by, &Ref::Id(a.app), &by_now).await;
        assert_eq!(known.unwrap().each, [KnownAgain::SomebodyElse]);

        // Once it was told, what is the same stays so, and the rest is there for good.
        let opened = crate::oidc::tests::opened(store, a.app, &a.member, None).await;
        assert_eq!(opened, Ok(hallkeep_core::CodeIssued::Issued));
        assert_eq!(ask(one, "kim", Some("1 there")).await, Ok(KnownAgain::Same));
        assert_eq!(ask(one, "x", None).await, Ok(KnownAgain::ToldAlready));
        let known = store.known_again(&by, &Ref::Id(a.app), &by_now).await;
        assert_eq!(known.unwrap().each, [KnownAgain::SomebodyElse]);
        // A name stays also when the app is added anew, so it is told apart, whatever the id is.
        for id in ["kim", "x"] {
            let known = ask(one, id, Some("another")).await;
            assert_eq!(known, Ok(KnownAgain::ToldAnotherName), "{id}");
        }
        // Without an id that is kept the app was told ours.
        let forgotten = "SET session_replication_role = replica; DELETE FROM app_person_ids";
        database.run(forgotten).await;
        assert_eq!(ask(one, "kim", None).await, Ok(KnownAgain::ToldAlready));
        assert_eq!(ask(two, "lee", None).await, Ok(KnownAgain::NoneKept));

        // Refusal: nobody asks about people or apps of another organization, or about whoever left.
        let nobody = Err(missing(Thing::Person));
        assert_eq!(ask(b.member.membership, "x", None).await, nobody);
        let left = format!("UPDATE memberships SET ended_at = now() WHERE id = '{one}'");
        database
            .run(format!("SET session_replication_role = replica; {left}"))
            .await;
        assert_eq!(ask(one, "kim", None).await, nobody);
        for app in [b.app, AppId::new()] {
            let known = store.known_again(&by, &Ref::Id(app), &[]).await;
            assert_eq!(known, Err(missing(Thing::App)));
        }
        // It is open to `b`, which has no say about it.
        let of_b = Acting::operator(b.organization);
        let known = store.known_again(&of_b, &Ref::Id(a.app), &[]).await;
        assert_eq!(known, Err(missing(Thing::App)));
    }

    /// Refusal: an app that would know nobody again who came gets no secret, whoever asks, until somebody says that it is
    /// right. Nobody meets that who moved nothing, whose app is in use, or whose people cannot open it.
    #[tokio::test]
    async fn an_app_that_knows_nobody_again_gets_no_secret() {
        let moving = Moving::begin().await;
        let (a, b) = (&moving.fixture.a, &moving.fixture.b);
        let (store, database) = (&moving.fixture.store, &moving.fixture.database);
        let (person, app) = (inside(store, a, &a.admin).await, Ref::Id(a.app));
        let key = NewKey {
            agent: "ops".to_owned(),
            role: Some(Role::Admin),
            read_only: false,
            apps: None,
            expires_at: now() + Duration::DAY,
            hash: [1; 32],
            may_end_sooner: true,
        };
        store.add_key(&person, &key, None, now()).await.unwrap();
        let agent = decide_key(store, [1; 32], now()).await.unwrap().unwrap();
        let secret = async |by: &Acting, without_ids: bool| {
            let made = store.new_app_secret(by, &app, None, [9; 32], without_ids, now());
            made.await.map(|(_, ids)| ids)
        };
        moving.nobody_opened_it().await;
        let access = "SET session_replication_role = replica; DELETE FROM access WHERE app_id";
        database
            .run(format!("{access} = '{}'", a.app.as_uuid()))
            .await;
        assert_eq!(secret(&person, false).await, Ok(None), "nobody came");
        for (member, id) in [(&a.member, "1"), (&a.shared, "2")] {
            moving.came(member, id).await;
        }
        // Nobody has access to it yet, so any of them can still get it: that is no way past either.
        let nobody_yet = |made| match made {
            Err(Error::Management(Failure::IdsNotKept(_, ids))) => ids.before_access && ids.of == 2,
            _ => false,
        };
        assert!(nobody_yet(secret(&person, false).await));
        for one in [&a.member, &a.shared] {
            let to = Holder::Person(one.membership);
            store
                .grant(&person, &app, &to, None, None, now())
                .await
                .unwrap();
        }
        let named = store.app(&person, &app).await.unwrap();
        let named = crate::manage::app_named(&named);
        let refused = |missing, told| {
            let ids = IdsMissing {
                missing,
                told,
                of: 2,
                before_access: false,
                not_before: None,
            };
            Err(Failure::IdsNotKept(named.clone(), ids).into())
        };
        let before = "SELECT client_secret_hash::text || version FROM oidc_connections JOIN apps ON id = app_id
            WHERE app_id";
        let before = format!("{before} = '{}'", a.app.as_uuid());
        let was = database.value(&before).await;
        for by in [&person, &agent, &Acting::operator(a.organization)] {
            assert_eq!(secret(by, false).await, refused(2, 0));
        }
        // An agent asks for a yes to that as well, and whoever says it reads so.
        let Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) =
            secret(&agent, true).await
        else {
            panic!("an agent does not say it alone");
        };
        assert!(matches!(
            asked.events[..],
            [Event::AppSecretMade {
                without_ids: true,
                ..
            }]
        ));
        assert_eq!(database.value(&before).await, was);
        assert_eq!(asked.risks, [hallkeep_core::Risk::ChangesWhoIsWho].into());
        // Whoever knows better says so, and the log has it.
        assert_eq!(secret(&person, true).await, Ok(None));
        let logged = "SELECT string_agg(coalesce(details->>'without_ids', 'no'), ' ' ORDER BY id) FROM audit_log
            WHERE kind = 'app_secret_made' AND organization_id";
        let logged = format!("{logged} = '{}'", a.organization.as_uuid());
        assert_eq!(database.value(&logged).await, "no true");
        // An app that is open to others keeps no ids, and may be in use there.
        moving
            .fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        assert_eq!(secret(&person, false).await, Ok(None), "open to others");
        let closed = "SET session_replication_role = replica; DELETE FROM app_organizations WHERE served_organization_id";
        database
            .run(format!("{closed} = '{}'", b.organization.as_uuid()))
            .await;
        assert_eq!(secret(&person, false).await, refused(2, 0));
        // Of some alone, it is said of how many.
        assert_eq!(moving.keep(&[("1", "kim")], false).await, Ok(()));
        let one_of_two = Some(IdsMissing {
            missing: 1,
            told: 0,
            of: 2,
            before_access: false,
            not_before: None,
        });
        assert_eq!(secret(&person, false).await, Ok(one_of_two));
        assert_eq!(secret(&person, true).await, Ok(None));
        let forgotten = "SET session_replication_role = replica; DELETE FROM app_person_ids";
        database.run(forgotten).await;
        assert_eq!(secret(&person, false).await, refused(2, 0));
        let opened = crate::oidc::tests::opened(store, a.app, &a.member, None).await;
        assert_eq!(opened, Ok(hallkeep_core::CodeIssued::Issued));
        // One who came in too early does not make it an app that is in use.
        assert_eq!(secret(&person, false).await, refused(1, 1));
        let lacks = store.app_lacks_ids(&person, a.app, now()).await;
        assert!(lacks.unwrap().is_some());
        let opened = crate::oidc::tests::opened(store, a.app, &a.shared, None).await;
        assert_eq!(opened, Ok(hallkeep_core::CodeIssued::Issued));
        assert_eq!(secret(&person, false).await, Ok(None), "it is in use");
        assert_eq!(store.app_lacks_ids(&person, a.app, now()).await, Ok(None));
    }

    /// Refusal: an organization does not learn who of its members belongs to another one as well. Whoever opened its app
    /// through that one gets the same answer as before, whether an id is kept for them or not.
    #[tokio::test]
    async fn an_organization_is_not_told_who_opened_its_app_through_another() {
        for is_kept in [false, true] {
            let moving = Moving::begin().await;
            let (fixture, a, b) = (&moving.fixture, &moving.fixture.a, &moving.fixture.b);
            let (store, app) = (&fixture.store, Ref::Id(a.app));
            let by = Acting::operator(a.organization);
            moving.nobody_opened_it().await;
            moving.came(&a.shared, "2").await;
            if is_kept {
                assert_eq!(moving.keep(&[("2", "lee")], true).await, Ok(()));
            }
            let who = a.shared.membership;
            let all = [
                asked(who, "2", "lee", None),
                asked(who, "2", "lee", Some("2 there")),
                asked(who, "2", "x", None),
                asked(who, "2", "lee", Some("x")),
                asked(who, "3", "lee", None),
                AskedAgain {
                    person: who,
                    there: None,
                },
            ];
            let before = store.known_again(&by, &app, &all).await;
            let first = if is_kept {
                KnownAgain::Same
            } else {
                KnownAgain::NoneKept
            };
            assert_eq!(before.as_ref().map(|all| all.each[0]), Ok(first));
            fixture
                .open_app(a.app, a.organization, b.organization)
                .await;
            let access = format!(
                "INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{}', '{}', '{}')",
                b.organization, a.app, b.shared.membership
            );
            fixture.database.run(access).await;
            let through = Some(b.organization);
            let opened = crate::oidc::tests::opened(store, a.app, &b.shared, through).await;
            assert_eq!(opened, Ok(hallkeep_core::CodeIssued::Issued));
            assert_eq!(store.known_again(&by, &app, &all).await, before);
            // Once they come through this one it is its own to know.
            let own = Some(a.organization);
            let opened = crate::oidc::tests::opened(store, a.app, &a.shared, own).await;
            assert_eq!(opened, Ok(hallkeep_core::CodeIssued::Issued));
            let after = store.known_again(&by, &app, &all).await.unwrap();
            assert_eq!(after.each[2], KnownAgain::ToldAlready);
        }
    }

    /// Refusal: a move gives nobody a way in as somebody who is there already, and joins nobody who left.
    #[tokio::test]
    async fn nobody_who_is_brought_gets_what_is_somebody_elses() {
        let moving = Moving::begin().await;
        let (database, a) = (&moving.fixture.database, &moving.fixture.a);
        let means = async || {
            let all = "SELECT md5(concat((SELECT string_agg(p::text, '' ORDER BY person_id) FROM passwords p),
                (SELECT string_agg(s::text, '' ORDER BY id) FROM second_steps s),
                (SELECT string_agg(e::text, '' ORDER BY id) FROM person_emails e),
                (SELECT string_agg(o::text, '' ORDER BY id) FROM people o)))";
            database.value(all).await
        };
        let before = means().await;
        let here = moving.bring(&comes("1", "Member-A@example.com")).await;
        assert_eq!(here, Ok(Brought::WasHere(a.member.membership)));
        // The page says the same before it, but for an address that is somebody's elsewhere (R43).
        let refuses = async |who: &Comes, why| {
            let met = match why {
                MoveRefused::NotSaid => Some(Meets::Stays(WhyStays::AddressNotSaid)),
                MoveRefused::CameAsAnother => Some(Meets::Stays(WhyStays::CameAsAnother)),
                MoveRefused::NameTaken => Some(Meets::Stays(WhyStays::SameLogin)),
                MoveRefused::Left => Some(Meets::Stays(WhyStays::LeftHere)),
                _ => None,
            };
            if who.id_there == "2" {
                assert_eq!(moving.meets(&[who]).await, [met], "{who:?}");
            }
            assert_eq!(moving.bring(who).await, Err(why), "{who:?}");
        };
        let says = async |said: bool| {
            let says = format!(
                "SET session_replication_role = replica;
                UPDATE memberships SET address_said = {said} WHERE id = '{}'",
                a.shared.membership
            );
            database.run(says).await;
        };
        says(false).await;
        refuses(&comes("2", "shared@example.com"), MoveRefused::NotSaid).await;
        says(true).await;
        // As an owner has it who typed theirs when they set Hallkeep up.
        let of = "FROM person_emails WHERE address = 'shared@example.com'";
        let at = database.value(&format!("SELECT verified_at {of}")).await;
        let shown = async |at: &str| {
            let shown = format!(
                "SET session_replication_role = replica;
                UPDATE person_emails SET verified_at = {at} WHERE address = 'shared@example.com'"
            );
            database.run(shown).await;
        };
        shown("NULL").await;
        refuses(&comes("2", "shared@example.com"), MoveRefused::NotSaid).await;
        shown(&format!("'{at}'")).await;
        // They came as somebody else already, or belong to another organization alone.
        refuses(
            &comes("2", "member-a@example.com"),
            MoveRefused::CameAsAnother,
        )
        .await;
        refuses(
            &comes("2", "member-b@example.com"),
            MoveRefused::BelongsElsewhere,
        )
        .await;
        // It is said before anybody is written down, and not by what then does not fit.
        let writes = "CREATE FUNCTION writes() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN RAISE EXCEPTION 'somebody was written down'; END $$;
            CREATE TRIGGER writes BEFORE INSERT ON people FOR EACH ROW EXECUTE FUNCTION writes()";
        database.run(writes).await;
        let elsewhere = comes("2", "member-b@example.com");
        refuses(&elsewhere, MoveRefused::BelongsElsewhere).await;
        database.run("DROP TRIGGER writes ON people").await;
        // The same id with another person's place, and with a new one.
        refuses(&comes("1", NEW), MoveRefused::CameAsAnother).await;
        // An app could read the two names as one.
        let mut same = comes("2", NEW);
        same.name_there = "1 THERE".to_owned();
        refuses(&same, MoveRefused::NameTaken).await;
        let left = "SELECT address FROM person_emails WHERE verified_at IS NOT NULL AND person_id";
        let left = format!("{left} = '{}'", a.ended.person.as_uuid());
        let left = database.value(&left).await;
        moving.fixture.joined_with(a.ended.membership, &left).await;
        refuses(&comes("2", &left), MoveRefused::Left).await;
        assert_eq!(means().await, before);
        assert_eq!(moving.count("known_elsewhere").await, "1");
        assert_eq!(
            moving
                .count("audit_log WHERE kind = 'member_brought'")
                .await,
            "1"
        );
    }

    /// Many at once, each by themselves: who is new, who came before, and two whose names there read the same.
    #[tokio::test]
    async fn an_owner_is_told_whom_this_organization_knows() {
        let moving = Moving::begin().await;
        let came = comes("1", NEW);
        assert!(matches!(moving.bring(&came).await, Ok(Brought::New(_))));
        let mut again = comes("1", "another@example.com");
        again.name_there = "Another name there".to_owned();
        let (mut one, mut two) = (
            comes("2", "two@example.com"),
            comes("3", "three@example.com"),
        );
        one.name_there = "Kim".to_owned();
        two.name_there = "KIM".to_owned();
        let new = comes("4", "four@example.com");
        let same = Some(Meets::Stays(WhyStays::SameLogin));
        // The address is the one here, whatever is written there by now.
        let here = |already| {
            let address = came.address.clone();
            // What they signed in as when they came is shown beside the one there, which takes its place.
            let login = Some(LoginHere {
                login: "1 there".to_owned(),
                stays: None,
            });
            Some(Meets::Here {
                already,
                address,
                login,
            })
        };
        assert_eq!(
            moving.meets(&[&again, &one, &two, &new]).await,
            [here(HereAlready::Waits), same.clone(), same, None]
        );
        // A member whose address is written in another way there.
        let member = comes("5", "SHARED@example.com");
        let shared = Meets::Here {
            already: HereAlready::Member,
            address: "shared@example.com".to_owned(),
            login: None,
        };
        assert_eq!(moving.meets(&[&member]).await, [Some(shared)]);
        assert_eq!(moving.meets(&[]).await, []);
        // Whoever became an owner before they were here is named, and nobody else is.
        let (store, a, b) = (&moving.fixture.store, &moving.fixture.a, &moving.fixture.b);
        let waits = |to| store.owners_who_wait(to);
        assert_eq!(waits(a.organization).await, Ok(Vec::new()));
        let brought = "SELECT membership_id FROM known_elsewhere";
        let brought = moving.fixture.database.value(brought).await;
        let brought = MembershipId::from_uuid(brought.parse().unwrap());
        moving
            .fixture
            .database
            .run(becomes(a, brought, "owner"))
            .await;
        // Their password ends as any other while another owner counts.
        assert_eq!(waits(a.organization).await, Ok(Vec::new()));
        let gone = "SET session_replication_role = replica; DELETE FROM membership_roles";
        let gone = format!("{gone} WHERE membership_id = '{}'", a.admin.membership);
        moving.fixture.database.run(gone).await;
        let owner = OwnerWaits {
            name: came.name.clone(),
            address: came.address.clone(),
        };
        assert_eq!(waits(a.organization).await, Ok(vec![owner]));
        assert_eq!(waits(b.organization).await, Ok(Vec::new()));
        let known = "SET session_replication_role = replica;
            UPDATE known_elsewhere SET came_at = now()";
        moving.fixture.database.run(known).await;
        assert_eq!(moving.meets(&[&again]).await, [here(HereAlready::Came)]);
        assert_eq!(waits(a.organization).await, Ok(Vec::new()));
        // Of everybody who came it is known what an app is told, until they are ended here.
        let from_there = |to| store.who_came_from_there(to);
        let kept = CameFromThere {
            id_there: "1".to_owned(),
            name: came.name.clone(),
            address: came.address.clone(),
            login: "1 there".to_owned(),
        };
        assert_eq!(from_there(a.organization).await, Ok(vec![kept]));
        assert_eq!(from_there(b.organization).await, Ok(Vec::new()));
        // Refusal: whoever has left here since does not come again by this.
        for came_at in ["now()", "NULL"] {
            let left = format!(
                "SET session_replication_role = replica;
                UPDATE known_elsewhere SET came_at = {came_at};
                UPDATE memberships SET ended_at = now() WHERE id = '{}'",
                brought.as_uuid()
            );
            moving.fixture.database.run(left).await;
            let left = Some(Meets::Stays(WhyStays::CameAndLeft));
            assert_eq!(moving.meets(&[&came]).await, [left], "{came_at}");
            assert_eq!(from_there(a.organization).await, Ok(Vec::new()));
        }
        // Nothing of another organization is told.
        let asked = AskedAbout {
            id_there: "1".to_owned(),
            login: "1 there".to_owned(),
            writes_login: false,
            address: NEW.to_owned(),
        };
        let other = moving.fixture.b.organization;
        let met = moving.fixture.store.who_meets(other, &[asked]).await;
        assert_eq!(met, Ok(BTreeMap::new()));
    }

    /// Refusal: no id makes somebody another person at an app, and either all of them are kept or none.
    #[tokio::test]
    async fn an_id_that_an_app_had_is_kept_only_where_it_makes_nobody_somebody_else() {
        let moving = Moving::begin().await;
        let (database, a) = (&moving.fixture.database, &moving.fixture.a);
        moving.came(&a.member, "1").await;
        moving.came(&a.shared, "2").await;
        let one = |who: &str, why| Err((Some(who.to_owned()), why));
        // Both have opened it.
        let opened = moving.keep(&[("1", "robin")], false).await;
        assert_eq!(opened, one("1", MoveRefused::OpenedAlready));
        // It is known also of whoever is in it no more.
        let in_no_more = "SET session_replication_role = replica; DELETE FROM auth_codes;
            DELETE FROM refresh_tokens; DELETE FROM front_sessions; DELETE FROM app_sessions";
        database.run(in_no_more).await;
        assert_ne!(moving.count("last_opened").await, "0");
        let opened = moving.keep(&[("1", "robin")], false).await;
        assert_eq!(opened, one("1", MoveRefused::OpenedAlready));
        moving.nobody_opened_it().await;
        // It takes the same yes as bringing them.
        let (a_move, print) = moving.by;
        let asks = [
            ((MoveId::new(), print), now(), MoveRefused::NotAgreed),
            ((a_move, [9; 32]), now(), MoveRefused::Changed),
            (moving.by, now() + MOVE_LASTS, MoveRefused::NotAgreed),
        ];
        for (by, at, why) in asks {
            let known = at_app(&[("1", "robin")], false);
            let (store, app) = (&moving.fixture.store, Ref::Id(a.app));
            let kept = store.keep_app_person_ids(a.organization, by, &app, &known, at);
            assert_eq!(kept.await.unwrap(), Err((None, why)));
        }
        let their = "SELECT subject FROM subjects WHERE organization_id";
        let their = format!(
            "{their} = '{}' AND person_id = '{}'",
            a.organization,
            a.admin.person.as_uuid()
        );
        let their = database.value(&their).await;
        let shout = their.to_uppercase();
        let long = "k".repeat(256);
        for (known, who, why) in [
            (vec![("1", "robin"), ("3", "kim")], "3", MoveRefused::Nobody),
            (vec![("1", "kim"), ("2", "kim")], "2", MoveRefused::IdTaken),
            // Not every app minds capitals.
            (vec![("1", "kim"), ("2", "KIM")], "2", MoveRefused::IdTaken),
            // Everybody else is told their id here, and nobody else may be told it.
            (vec![("1", their.as_str())], "1", MoveRefused::IdTaken),
            (vec![("1", shout.as_str())], "1", MoveRefused::IdTaken),
            (vec![("1", "")], "1", MoveRefused::IdInvalid),
            (vec![("1", "robin ")], "1", MoveRefused::IdInvalid),
            (vec![("1", "r\u{f6}bin")], "1", MoveRefused::IdInvalid),
            (vec![("1", "ro\nbin")], "1", MoveRefused::IdInvalid),
            (vec![("1", long.as_str())], "1", MoveRefused::IdInvalid),
        ] {
            assert_eq!(moving.keep(&known, true).await, one(who, why), "{known:?}");
        }
        let none = Err((None, MoveRefused::ServesOthers));
        let serves = format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ('{}', '{}', '{}')",
            a.organization, a.app, moving.fixture.b.organization
        );
        database.run(serves).await;
        assert_eq!(moving.keep(&[("1", "robin")], false).await, none);
        let closed =
            "DELETE FROM app_organizations WHERE organization_id <> served_organization_id";
        database.run(closed).await;
        // The app would be told what they signed in as when they came, and an owner read another.
        let another = BTreeMap::from([(
            "1".to_owned(),
            IdAtApp {
                called: "robin".to_owned(),
                login: Some("kim".to_owned()),
            },
        )]);
        let (store, app) = (&moving.fixture.store, Ref::Id(a.app));
        let kept = store.keep_app_person_ids(a.organization, moving.by, &app, &another, now());
        assert_eq!(kept.await.unwrap(), one("1", MoveRefused::OtherLogin));
        assert_eq!(moving.count("app_person_ids").await, "0");
        // An app that is not here, or is another organization's, has nothing to look at.
        for app in [
            Ref::Name("nowhere".to_owned()),
            Ref::Id(moving.fixture.b.app),
        ] {
            let looked = store.look_at_app_person_ids(a.organization, &app, &another);
            assert_eq!(looked.await, Ok(None));
        }

        assert_eq!(
            moving.keep(&[("1", "robin"), ("2", "Kim")], true).await,
            Ok(())
        );
        // Once more the same, as when the first answer was lost.
        assert_eq!(moving.keep(&[("1", "robin")], true).await, Ok(()));
        for robins in ["robin", "ROBIN"] {
            let theirs = moving.keep(&[("1", "robin"), ("2", robins)], true).await;
            assert_eq!(theirs, one("2", MoveRefused::IdTaken));
        }
        assert_eq!(moving.count("app_person_ids").await, "2");
        assert_eq!(
            moving
                .count("audit_log WHERE kind = 'app_person_id_kept'")
                .await,
            "2"
        );

        let saml = format!(
            "INSERT INTO saml_connections (organization_id, app_id, entity_id, checks_requests,
                name_format, name_from, signed)
            VALUES ('{}', '{}', 'https://wiki.example.com', false, 'email', 'address', 'both')",
            a.organization, a.app
        );
        database.run(saml).await;
        let saml = moving.keep(&[("1", "robin")], false).await;
        assert_eq!(saml, Err((None, MoveRefused::UsesSaml)));
    }

    /// Refusal: whom an app knew by an id is that person for good, also after they left. No id is one that we made
    /// for somebody else, whichever of the two comes first.
    #[tokio::test]
    async fn an_id_at_an_app_is_one_persons_for_good() {
        use hallkeep_core::Departures;

        let moving = Moving::begin().await;
        let (fixture, store) = (&moving.fixture, &moving.fixture.store);
        let (database, a) = (&fixture.database, &fixture.a);
        moving.came(&a.member, "1").await;
        moving.came(&a.shared, "2").await;
        moving.nobody_opened_it().await;
        assert_eq!(moving.keep(&[("1", "robin")], false).await, Ok(()));
        let by = Acting::operator(a.organization);
        let left = store.end_membership(&by, a.member.membership, now()).await;
        left.unwrap();
        let theirs = moving.keep(&[("2", "robin")], false).await;
        assert_eq!(theirs, Err((Some("2".to_owned()), MoveRefused::IdTaken)));
        assert_eq!(moving.count("app_person_ids").await, "1");

        let id = Uuid::now_v7();
        let kept = |person: PersonId| {
            format!(
                "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
                VALUES ('{}', '{}', '{}', '{}')",
                a.organization,
                a.app,
                person.as_uuid(),
                id.to_string().to_uppercase()
            )
        };
        let gone = "SET session_replication_role = replica; DELETE FROM subjects";
        database.run(gone).await;
        // In the person's own scope, as when they first open an app.
        let make = async |person: PersonId| {
            let made = store.as_person(person, |mut tx| async move {
                sqlx::query(
                    "INSERT INTO subjects (organization_id, person_id, subject) VALUES ($1, $2, $3)",
                )
                .bind(a.organization.as_uuid())
                .bind(person.as_uuid())
                .bind(id)
                .execute(tx.connection())
                .await?;
                Ok((tx, ()))
            });
            made.await
        };
        database.run(kept(a.shared.person)).await;
        let state = "23505".to_owned();
        assert_eq!(make(a.admin.person).await, Err(Error::Refused { state }));
        // What the app called them can be what we call them.
        assert_eq!(make(a.shared.person).await, Ok(()));

        database
            .run("SET session_replication_role = replica; DELETE FROM app_person_ids")
            .await;
        let mut superuser = database.superuser().await;
        let done = sqlx::query(AssertSqlSafe(kept(a.admin.person))).execute(&mut superuser);
        let error = done.await.unwrap_err();
        let constraint = error.as_database_error().unwrap().constraint();
        assert_eq!(constraint, Some("one_person_by_an_id"));
        database.run(kept(a.shared.person)).await;
    }

    /// Refusal R43: what comes of an address that an admin wrote for a member does not tell whether somebody has
    /// shown it, or whether it is right.
    #[tokio::test]
    async fn an_address_that_an_admin_wrote_says_nothing_of_whose_it_is() {
        const GUESS: &str = "guess@example.com";
        let said = |is_right: &str| format!("address_said = {is_right}");
        for (shown_by, says, is_here) in [
            (None, said("false"), true),
            (Some("them"), said("false"), true),
            (Some("somebody else"), said("false"), true),
            // They said so once, and it is somebody else's by now.
            (Some("somebody else"), said("true"), true),
            (None, said("true"), true),
            (None, said("false"), false),
            (Some("them"), said("true"), false),
            (Some("somebody else"), said("true"), false),
        ] {
            let moving = Moving::begin().await;
            let (database, a, b) = (
                &moving.fixture.database,
                &moving.fixture.a,
                &moving.fixture.b,
            );
            let them = &a.shared;
            let shown = match shown_by {
                Some("them") => them.person,
                _ => b.member.person,
            };
            let shows = format!(
                "INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (gen_random_uuid(), '{}', '{GUESS}', now())",
                shown.as_uuid()
            );
            let shows = if shown_by.is_some() {
                shows
            } else {
                String::new()
            };
            let ended = if is_here { "NULL" } else { "now()" };
            let written = format!(
                "SET session_replication_role = replica;
                UPDATE memberships SET address = '{GUESS}', {says}, ended_at = {ended} WHERE id = '{}';
                {shows}",
                them.membership
            );
            database.run(written).await;
            let all = async || {
                let people = moving.count("people").await;
                (people, moving.count("audit_log").await)
            };
            let before = all().await;
            let why = if is_here {
                MoveRefused::NotSaid
            } else {
                MoveRefused::Left
            };
            let brought = moving.bring(&comes("9", "Guess@example.com")).await;
            assert_eq!(brought, Err(why), "{shown_by:?} {says}");
            assert_eq!(all().await, before);
        }

        // Of a member who has shown an address that is written for nobody here, the answer is that for anybody.
        let moving = Moving::begin().await;
        let other = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{}', '{GUESS}', now())",
            moving.fixture.a.member.person.as_uuid()
        );
        moving.fixture.database.run(other).await;
        let brought = moving.bring(&comes("9", GUESS)).await;
        assert_eq!(brought, Err(MoveRefused::BelongsElsewhere));
    }

    /// Refusal: the yes of an owner who has left since is none.
    #[tokio::test]
    async fn an_owner_who_left_agreed_to_nothing() {
        let moving = Moving::begin().await;
        let a = &moving.fixture.a;
        let left = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            a.admin.membership
        );
        moving.fixture.database.run(left).await;
        let brought = moving.bring(&comes("7", NEW)).await;
        assert_eq!(brought, Err(MoveRefused::NotAgreed));
        let kept = moving.keep(&[], false).await;
        assert_eq!(kept, Err((None, MoveRefused::NotAgreed)));
    }

    /// Refusal: whoever comes while a second run is about to replace their password keeps the one that they chose.
    #[tokio::test]
    async fn whoever_comes_during_a_second_run_keeps_what_they_chose() {
        let moving = Moving::begin().await;
        let (store, database) = (&moving.fixture.store, &moving.fixture.database);
        let mut who = comes("7", NEW);
        let brought = moving.bring(&who).await;
        assert!(matches!(brought, Ok(Brought::New(_))));
        who.password = password("newer there", Beside::Nothing);

        let mut coming = database.superuser().await;
        let person = who.person.as_uuid();
        let holds = format!(
            "SET hallkeep.person = '{person}'; BEGIN;
            SELECT FROM people WHERE id = '{person}' FOR UPDATE"
        );
        coming.execute(AssertSqlSafe(holds)).await.unwrap();
        let comes = async {
            // The run has read by now that they did not come yet.
            database.until_one_waits().await;
            let came = format!(
                "UPDATE passwords SET hash = 'chosen here' WHERE person_id = '{person}';
                UPDATE known_elsewhere SET came_at = now() WHERE person_id = '{person}'; COMMIT"
            );
            coming.execute(AssertSqlSafe(came)).await.unwrap();
        };
        let (again, ()) = tokio::join!(moving.bring(&who), comes);
        assert!(matches!(again, Ok(Brought::Again(_))));
        let hash = store.password_of(NEW).await.unwrap().hash;
        assert_eq!(hash.as_deref(), Some("chosen here"));
    }

    /// An app that is removed while people are signed in to it is told by the id that it knows them by. When all is
    /// told, the id goes too, and what is kept of which addresses it was told.
    #[tokio::test]
    async fn an_app_that_is_removed_hears_the_id_that_it_knows() {
        let moving = Moving::begin().await;
        let (fixture, a) = (&moving.fixture, &moving.fixture.a);
        let (store, database) = (&fixture.store, &fixture.database);
        moving.came(&a.member, "1").await;
        let signed_in = "SET session_replication_role = replica;
            UPDATE oidc_connections SET tell_sign_out_address = 'https://wiki.example.com/out';
            DELETE FROM jobs; DELETE FROM auth_codes; UPDATE app_sessions SET ended_at = NULL";
        database.run(signed_in).await;
        let kept = format!(
            "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
            VALUES ('{}', '{}', '{}', 'robin')",
            a.organization,
            a.app,
            a.member.person.as_uuid()
        );
        database.run(kept).await;
        let by = Acting::operator(a.organization);
        let removed = store.remove_app(&by, &Ref::Id(a.app), None).await;
        removed.unwrap();
        fixture.write_ends().await;
        let heard = format!(
            "SELECT concat_ws(' ', count(*), string_agg(DISTINCT data ->> 'subject', ' ')) FROM jobs
            WHERE kind = 'tell_signed_out' AND membership_id = '{}'",
            a.member.membership
        );
        assert_eq!(database.value(heard).await, "1 robin");

        for (days, left) in [(29, "1"), (31, "0")] {
            let ago =
                format!("UPDATE removed_apps SET removed_at = now() - interval '{days} days'");
            database.run(ago).await;
            store.remove_expired().await.unwrap();
            assert_eq!(moving.count("app_person_ids").await, left, "{days}");
            let told = format!(
                "SELECT count(*) FROM told_addresses WHERE app_id = '{}'",
                a.app
            );
            let is_kept = database.value(told).await != "0";
            assert_eq!(is_kept, left == "1", "{days}");
        }
        // Another app's stay.
        assert_ne!(moving.count("told_addresses").await, "0");
    }

    /// Refusal: an app is not said to know somebody by an id that is kept for another app, nor by somebody else's.
    #[tokio::test]
    async fn whom_an_app_knew_before_is_told_of_that_app_alone() {
        let moving = Moving::begin().await;
        let (store, a) = (&moving.fixture.store, &moving.fixture.a);
        moving.came(&a.member, "1").await;
        moving.nobody_opened_it().await;
        assert_eq!(moving.keep(&[("1", "robin")], false).await, Ok(()));
        let other = AppId::new();
        let another_app = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{other}', organization_id, issuer_id, 'crm', 'Crm' FROM apps
                WHERE id = '{0}';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{1}', '{other}', '{1}')",
            a.app, a.organization
        );
        moving.fixture.database.run(another_app).await;
        let by = Acting::operator(a.organization);
        for (app, expected) in [(a.app, vec![a.member.membership]), (other, Vec::new())] {
            let page = Page {
                after: None,
                limit: 100,
            };
            let (app, all) = (Ref::Id(app), OpeningFilter::default());
            let who = store.who_can_open(&by, &app, &all, page, now()).await;
            let who = who.unwrap().items.into_iter().map(|one| one.what);
            let known: Vec<_> = who
                .filter(|one| one.known_before)
                .map(|one| one.id)
                .collect();
            assert_eq!(known, expected);
        }
    }

    /// Refusal: once an app is open to another organization, what it can have been told stays for everybody alike,
    /// also when it is closed again.
    #[tokio::test]
    async fn what_an_app_was_open_to_others_with_stays_for_everybody_alike() {
        let moving = Moving::begin().await;
        let (database, a) = (&moving.fixture.database, &moving.fixture.a);
        for (member, id) in [(&a.member, "1"), (&a.shared, "2")] {
            moving.came(member, id).await;
        }
        moving.nobody_opened_it().await;
        let ids = [("1", "robin"), ("2", "kim")];
        let opened = format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ('{}', '{}', '{}')",
            a.organization, a.app, moving.fixture.b.organization
        );
        // Whoever keeps ids waits for an organization that is just coming.
        let mut comes = database.superuser().await;
        let begun = format!("BEGIN; {opened}");
        comes.execute(AssertSqlSafe(begun)).await.unwrap();
        let (store, app, known) = (&moving.fixture.store, Ref::Id(a.app), at_app(&ids, true));
        let keeps = store.keep_app_person_ids(a.organization, moving.by, &app, &known, now());
        let mut keeps = std::pin::pin!(keeps);
        let soon = std::time::Duration::from_secs(1);
        let waits = tokio::time::timeout(soon, &mut keeps).await;
        assert!(waits.is_err(), "{waits:?}");
        comes.execute("COMMIT").await.unwrap();
        let kept = keeps.await.unwrap();
        assert_eq!(kept, Err((None, MoveRefused::ServesOthers)));

        let closed =
            "DELETE FROM app_organizations WHERE organization_id <> served_organization_id";
        database.run(closed).await;
        assert_eq!(moving.keep(&ids, true).await, Ok(()));
        assert_eq!(moving.was_told("1").await, "false");
        let owner = Acting::operator(a.organization);
        let offered = store.offer_app(&owner, &app, moving.fixture.b.organization, None, now());
        let offered = offered.await.unwrap().into_inner();
        let other = inside(store, &moving.fixture.b, &moving.fixture.b.admin).await;
        store.accept_offer(&other, offered.id).await.unwrap();
        let by_now = [("1", "one"), ("2", "two")];
        let stay = by_now.map(|(id, _)| (id.to_owned(), MoveRefused::NameTold));
        for is_open in [true, false] {
            if !is_open {
                database.run(closed).await;
            }
            for id in ["1", "2"] {
                assert_eq!(moving.was_told(id).await, "true", "{id} {is_open}");
            }
            let put = moving.put_right(&by_now).await;
            assert_eq!(put, Ok(BTreeMap::from(stay.clone())));
        }
        let another = moving.keep(&[("1", "sam")], true).await;
        assert_eq!(
            another,
            Err((Some("1".to_owned()), MoveRefused::HasAnother))
        );
        assert_eq!(moving.names().await, "1 1 there, 2 2 there");

        // A customer that is made for the app is another one too.
        moving.no_app_was_told().await;
        assert_eq!(moving.was_told("1").await, "false");
        let customer = crate::customers::tests::customer(a.app, 1);
        let made = hallkeep_core::Customers::make_customer(store, &owner, &customer, None, now());
        made.await.unwrap();
        for id in ["1", "2"] {
            assert_eq!(moving.was_told(id).await, "true", "{id}");
        }

        // They go with the app all the same.
        let gone = format!(
            "SET session_replication_role = replica; DELETE FROM apps WHERE id = '{0}';
            INSERT INTO removed_apps (app_id, removed_at) VALUES ('{0}', now() - interval '31 days')",
            a.app
        );
        database.run(gone).await;
        store.remove_expired().await.unwrap();
        assert_eq!(moving.count("app_person_ids").await, "0");
    }

    /// Who has each other's things can have them both, and whoever waits for one that stays waits in vain, with all
    /// who wait for them.
    #[test]
    fn whoever_waits_for_somebody_who_stays_waits_in_vain() {
        for (wants, in_vain) in [
            (vec![(1, None)], vec![]),
            (vec![(1, Some(2)), (2, Some(1))], vec![]),
            (vec![(1, Some(2)), (2, Some(3)), (3, None)], vec![]),
            (
                vec![(1, Some(2)), (2, Some(3)), (3, Some(9)), (4, None)],
                vec![1, 2, 3],
            ),
            (vec![(1, Some(2)), (2, Some(1)), (3, Some(9))], vec![3]),
        ] {
            let vain = who_waits_in_vain(&wants.iter().copied().collect());
            assert_eq!(vain, in_vain.into_iter().collect(), "{wants:?}");
        }
    }

    /// An owner's yes gives those who came the names that they have there by now, and an app hears of that one.
    /// Two can have each other's, and somebody new one that was let go of.
    #[tokio::test]
    async fn a_name_from_there_is_put_right_by_the_next_yes() {
        let moving = Moving::begin().await;
        let a = &moving.fixture.a;
        for (member, id) in [(&a.member, "1"), (&a.shared, "2")] {
            moving.came(member, id).await;
        }
        assert!(matches!(
            moving.bring(&comes("3", NEW)).await,
            Ok(Brought::New(_))
        ));
        moving.nobody_opened_it().await;
        let ids = [("1", "robin"), ("2", "kim")];
        assert_eq!(moving.keep(&ids, true).await, Ok(()));
        let named = |id: &str, name: &str| {
            let mut who = comes(id, &format!("{id}@example.com"));
            who.name_there = name.to_owned();
            who
        };
        // The third takes a name that differs from their own in nothing but capitals.
        let by_now = [("1", "2 there"), ("2", "1 there"), ("3", "3 THERE")];
        let all: Vec<_> = by_now.iter().map(|(id, name)| named(id, name)).collect();
        let met = moving.meets(&all.iter().collect::<Vec<_>>()).await;
        for (one, (id, _)) in met.iter().zip(by_now) {
            let login = Some(LoginHere {
                login: format!("{id} there"),
                stays: None,
            });
            assert!(matches!(one, Some(Meets::Here { login: is, .. }) if *is == login));
        }
        assert_eq!(moving.put_right(&by_now).await, Ok(BTreeMap::new()));
        assert_eq!(moving.names().await, "1 2 there, 2 1 there, 3 3 THERE");
        assert_eq!(moving.told(&a.member).await.as_deref(), Some("2 there"));
        // Once more the same does nothing.
        assert_eq!(moving.put_right(&by_now).await, Ok(BTreeMap::new()));
        let log = "audit_log WHERE kind = 'brought_name_changed'";
        assert_eq!(moving.count(log).await, "3");

        // The organization says what their name was, and only they say that they came.
        let person = "SELECT person_id FROM known_elsewhere WHERE id_there = '3'";
        let person = moving.fixture.database.value(person).await;
        for (scope, change) in [
            (
                format!("organization = '{}'", a.organization),
                "came_at = now()",
            ),
            (format!("person = '{person}'"), "name_there = 'x'"),
        ] {
            let mut superuser = moving.fixture.database.superuser().await;
            let change = format!(
                "SET hallkeep.{scope}; UPDATE known_elsewhere SET {change} WHERE id_there = '3'"
            );
            let done = superuser.execute(AssertSqlSafe(change.clone())).await;
            let error = done.unwrap_err();
            let code = error.as_database_error().unwrap().code().unwrap();
            assert_eq!(code, "23001", "{change}");
        }

        // Somebody new gets one that is let go of by the same yes, and not before.
        let (one, new) = (named("1", "robin"), named("4", "2 There"));
        assert!(matches!(
            &moving.meets(&[&one, &new]).await[..],
            [Some(_), None]
        ));
        assert_eq!(moving.bring(&new).await, Err(MoveRefused::NameTaken));
        assert_eq!(
            moving.put_right(&[("1", "robin")]).await,
            Ok(BTreeMap::new())
        );
        assert!(matches!(moving.bring(&new).await, Ok(Brought::New(_))));

        // So it is with the ids of an app: each has what the other had.
        let known = [("1", "kim"), ("2", "robin")].map(|(id, called)| {
            let one = IdAtApp {
                called: called.to_owned(),
                login: None,
            };
            (id.to_owned(), one)
        });
        let known = BTreeMap::from(known);
        let (store, app) = (&moving.fixture.store, Ref::Id(a.app));
        let looked = store.look_at_app_person_ids(a.organization, &app, &known);
        let both = BTreeSet::from(["1".to_owned(), "2".to_owned()]);
        assert_eq!(looked.await.unwrap().unwrap().unwrap().together, both);
        let kept = store.keep_app_person_ids(a.organization, moving.by, &app, &known, now());
        assert_eq!(kept.await.unwrap(), Ok(()));
        let ids = "SELECT string_agg(k.id_there || ' ' || i.called, ', ' ORDER BY k.id_there)
            FROM app_person_ids i JOIN known_elsewhere k USING (organization_id, person_id)";
        assert_eq!(moving.fixture.database.value(ids).await, "1 kim, 2 robin");
    }

    /// Refusal: nobody gets the name or the id of somebody who keeps it, also when two swap theirs and a third wants
    /// one of them, or when somebody wants that of one who cannot get another.
    #[tokio::test]
    async fn nobody_gets_the_name_or_the_id_of_whoever_keeps_it() {
        use hallkeep_core::Departures;

        let moving = Moving::begin().await;
        let a = &moving.fixture.a;
        for (member, id) in [(&a.member, "1"), (&a.shared, "2")] {
            moving.came(member, id).await;
        }
        for id in ["3", "4"] {
            let new = moving.bring(&comes(id, &format!("{id}@example.com"))).await;
            assert!(matches!(new, Ok(Brought::New(_))));
        }
        moving.nobody_opened_it().await;
        let before = "1 1 there, 2 2 there, 3 3 there, 4 4 there";
        let refused = async |by_now: &[(&str, &str)], who: &[&str], after: &str| {
            let taken = who
                .iter()
                .map(|id| (id.to_string(), MoveRefused::NameTaken));
            let put = moving.put_right(by_now).await;
            assert_eq!(put, Ok(taken.collect()), "{by_now:?}");
            assert_eq!(moving.names().await, after, "{by_now:?}");
        };
        refused(&[("1", "2 THERE")], &["1"], before).await;
        // Both read the same.
        refused(&[("1", "Kim"), ("2", "KIM")], &["1", "2"], before).await;
        // The first waits for the second, who waits for one who stays.
        refused(&[("1", "2 there"), ("2", "3 there")], &["1", "2"], before).await;
        // Two swap, and the third wants one of theirs.
        let three = [("1", "2 there"), ("2", "1 there"), ("3", "1 There")];
        refused(&three, &["2", "3", "1"], before).await;
        let after = "1 2 there, 2 1 there, 3 3 there, 4 4 there";
        refused(&three[..2], &[], after).await;
        refused(&three[2..], &["3"], after).await;
        // An owner reads that whoever can write theirs keeps it, and whoever waits for that one waits in vain.
        let asked = [("1", "free", true), ("4", "2 there", false)];
        let asked = asked.map(|(id, login, writes_login)| AskedAbout {
            id_there: id.to_owned(),
            login: login.to_owned(),
            writes_login,
            address: format!("{id}@example.com"),
        });
        let met = moving.fixture.store.who_meets(a.organization, &asked).await;
        let stays = met.unwrap().into_values().map(|one| match one {
            Meets::Here { login, .. } => login.unwrap().stays,
            Meets::Stays(why) => panic!("{why:?}"),
        });
        let stays: Vec<_> = stays.collect();
        let expected = [WhyLoginStays::TheyWriteIt, WhyLoginStays::Taken].map(Some);
        assert_eq!(stays, expected);
        // Whoever left keeps theirs.
        let by = Acting::operator(a.organization);
        let left = moving
            .fixture
            .store
            .end_membership(&by, a.shared.membership, now());
        left.await.unwrap();
        refused(&[("1", "1 there")], &["1"], after).await;
        // By the yes to this alone, and for as long as that lasts.
        let (a_move, print) = moving.by;
        let store = &moving.fixture.store;
        let names = BTreeMap::from([("4".to_owned(), "lee".to_owned())]);
        for (by, at, why) in [
            ((MoveId::new(), print), now(), MoveRefused::NotAgreed),
            ((a_move, [9; 32]), now(), MoveRefused::Changed),
            (moving.by, now() + MOVE_LASTS, MoveRefused::NotAgreed),
        ] {
            let put = store.put_names_right(a.organization, by, &names, at).await;
            assert_eq!(put, Ok(Err(why)));
        }
        assert_eq!(moving.names().await, after);

        // The same with their ids at an app.
        let all = [("1", "one"), ("3", "three"), ("4", "four")];
        assert_eq!(moving.keep(&all, false).await, Ok(()));
        for (known, who) in [
            (vec![("1", "THREE")], "1"),
            (vec![("1", "three"), ("3", "four")], "1"),
            (vec![("1", "three"), ("3", "one"), ("4", "One")], "4"),
        ] {
            let kept = moving.keep(&known, false).await;
            let taken = Err((Some(who.to_owned()), MoveRefused::IdTaken));
            assert_eq!(kept, taken, "{known:?}");
        }
    }

    /// Refusal: no name and no id changes at an app that was told of them: by a sign-in, also one that is over and
    /// of which the log knows nothing any more, by one through another organization, and by an account in it. The
    /// database holds it as well.
    #[tokio::test]
    async fn no_name_and_no_id_changes_once_an_app_was_told_of_somebody() {
        let moving = Moving::begin().await;
        let (fixture, a) = (&moving.fixture, &moving.fixture.a);
        let (store, database) = (&fixture.store, &fixture.database);
        for (member, id) in [(&a.member, "1"), (&a.shared, "2")] {
            moving.came(member, id).await;
        }
        let forgotten = "SET session_replication_role = replica; DELETE FROM app_person_ids";
        let provisioned = format!(
            "INSERT INTO provisioning (organization_id, app_id, address, token, ways, closing, puts_right)
            VALUES ('{0}', '{1}', 'https://wiki.example.com/scim', 'sealed', '{{}}', 'deactivate', false);
            INSERT INTO app_accounts (organization_id, app_id, membership_id) VALUES ('{0}', '{1}', '{2}')",
            a.organization, a.app, a.shared.membership
        );
        database.run(provisioned).await;
        fixture
            .open_app(a.app, a.organization, fixture.b.organization)
            .await;
        for (telling, who, id) in [
            ("signs in", &a.member, "1"),
            ("through another", &fixture.b.shared, "2"),
            ("account", &a.shared, "2"),
        ] {
            moving.nobody_opened_it().await;
            let served = "SET session_replication_role = replica;
                DELETE FROM app_organizations WHERE organization_id <> served_organization_id";
            database.run(format!("{served}; {forgotten}")).await;
            assert_eq!(moving.keep(&[(id, "robin")], true).await, Ok(()));
            assert_eq!(moving.was_told(id).await, "false", "{telling}");
            match telling {
                "account" => {
                    let has = "UPDATE app_accounts SET known_as = '{shared@example.com}'";
                    database.run(has).await;
                }
                _ => {
                    let b = fixture.b.organization;
                    let through = (telling == "through another").then_some(b);
                    if through.is_some() {
                        fixture.open_app(a.app, a.organization, b).await;
                        let access = format!(
                            "INSERT INTO access (id, organization_id, app_id, membership_id)
                            VALUES (gen_random_uuid(), '{b}', '{}', '{}')",
                            a.app, who.membership
                        );
                        database.run(access).await;
                    }
                    let opened = crate::oidc::tests::opened(store, a.app, who, through).await;
                    assert_eq!(opened, Ok(hallkeep_core::CodeIssued::Issued));
                    let last = "SELECT organization_id FROM audit_log WHERE kind = 'app_opened'
                        ORDER BY id DESC LIMIT 1";
                    let of = through.unwrap_or(a.organization);
                    assert_eq!(database.value(last).await, of.to_string(), "{telling}");
                    // Nothing else is left of it.
                    moving.nobody_opened_it().await;
                    database.run(served).await;
                }
            }
            assert_eq!(moving.was_told(id).await, "true", "{telling}");
            let mut by_now = comes(id, "any@example.com");
            by_now.name_there = "robin by now".to_owned();
            let stays = Some(WhyLoginStays::Told(vec![AppHere {
                name: Some("wiki".to_owned()),
                title: "Wiki".to_owned(),
            }]));
            let login = LoginHere {
                login: format!("{id} there"),
                stays,
            };
            let met = moving.meets(&[&by_now]).await;
            assert!(
                matches!(&met[..], [Some(Meets::Here { login: Some(is), .. })] if *is == login),
                "{telling}: {met:?}"
            );
            let told = BTreeMap::from([(id.to_owned(), MoveRefused::NameTold)]);
            assert_eq!(moving.put_right(&[(id, "robin by now")]).await, Ok(told));
            let another = Err((Some(id.to_owned()), MoveRefused::HasAnother));
            assert_eq!(moving.keep(&[(id, "robin-2")], true).await, another);
            for change in [
                "UPDATE known_elsewhere SET name_there = 'x' || name_there",
                "DELETE FROM app_person_ids",
                "UPDATE app_person_ids SET told_at = NULL",
            ] {
                let mut superuser = database.superuser().await;
                let scope = format!("SET hallkeep.organization = '{}'", a.organization);
                superuser.execute(AssertSqlSafe(scope)).await.unwrap();
                let change = format!("{change} WHERE person_id = '{}'", who.person.as_uuid());
                let error = superuser.execute(AssertSqlSafe(change.clone())).await;
                let error = error.unwrap_err();
                let code = error.as_database_error().unwrap().code().unwrap();
                assert_eq!(code, "23001", "{telling}: {change}");
            }
        }
        // An app that knows them by that name, and is told no other, was told it too.
        moving.nobody_opened_it().await;
        database.run(forgotten).await;
        assert_eq!(moving.keep(&[("1", "1 there")], false).await, Ok(()));
        let opened = crate::oidc::tests::opened(store, a.app, &a.member, None).await;
        assert_eq!(opened, Ok(hallkeep_core::CodeIssued::Issued));
        let told = BTreeMap::from([("1".to_owned(), MoveRefused::NameTold)]);
        assert_eq!(moving.put_right(&[("1", "robin")]).await, Ok(told));
        // One that knows them by something else was told no name.
        let otherwise =
            "SET session_replication_role = replica; UPDATE app_person_ids SET called = 'x'";
        database.run(otherwise).await;
        assert_eq!(
            moving.put_right(&[("1", "robin")]).await,
            Ok(BTreeMap::new())
        );
    }

    /// Refusal: what somebody signed in as elsewhere is told to no app that did not know it.
    #[tokio::test]
    async fn only_an_app_that_knew_it_is_told_the_name_from_there() {
        let moving = Moving::begin().await;
        let a = &moving.fixture.a;
        for (member, id) in [(&a.member, "1"), (&a.shared, "2")] {
            moving.came(member, id).await;
        }
        moving.nobody_opened_it().await;
        assert_eq!(moving.keep(&[("1", "robin")], true).await, Ok(()));
        assert_eq!(moving.keep(&[("2", "kim")], false).await, Ok(()));
        let told = async |who: &Member, app| moving.told_at(who, app).await;
        assert_eq!(
            told(&a.member, Some(a.app)).await.as_deref(),
            Some("1 there")
        );
        assert_eq!(told(&a.member, Some(AppId::new())).await, None);
        assert_eq!(told(&a.member, None).await, None);
        assert_eq!(told(&a.shared, Some(a.app)).await, None);
        assert_eq!(told(&a.admin, Some(a.app)).await, None);
    }

    #[test]
    fn what_is_brought_is_never_written_out() {
        let sealed = Beside::Digits {
            id: Uuid::now_v7(),
            sealed: b"sealed-key".to_vec(),
        };
        let who = Comes {
            password: password("its-hash", sealed),
            ..comes("7", NEW)
        };
        let out = format!("{who:?}");
        assert!(
            !out.contains("its-hash") && !out.contains("115, 101"),
            "{out}"
        );
    }
}

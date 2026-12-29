//! Starting the recovery of someone who cannot sign in (ticket 12). Whoever starts it never sees the
//! link: it goes to the person's own address, through the operator's mail server.

use axum::http::Method;
use hallkeep_core::{MembershipId, Permission, StartedBy, Thing};
use hallkeep_keys::recovery_started;
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Route};
use crate::shown::Note;

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::POST,
            "/people/{person}/recovery",
            "start_recovery",
            "Sends a person who cannot sign in a link to get back in.",
            Permission::StartRecovery,
            Shape::of::<RecoveryStarted>(),
            start,
        )
        .more("First make sure that it is really them who asks, such as by calling them: starting it says that you know them, and takes the place of their second step in this organization. The link goes to their own address and is shown to nobody else. It works once, for an hour. For somebody whom a move from another login server brought and who was never signed in here it is seven days, unless they have a role inside Hallkeep. Nobody starts one for someone with a role above their own, or for themselves, and a key counts as whoever made it. Five letters go to one person in a day, those of invitations among them. It takes the mail server of whoever runs Hallkeep."),
        Route::inside(
            Method::DELETE,
            "/people/{person}/recovery",
            "stop_recovery",
            "Stops what was started so that a person gets back in.",
            Permission::StartRecovery,
            Shape::of::<RecoveryStopped>(),
            stop,
        )
        .more("A letter that waits does not go out any more, and no link works that was sent because somebody of this organization started a recovery. Whoever used one before is back in, and this does not undo it. What the person asked for themselves goes on. The answer is the same whether there was anything or not, and where nothing was started here in the last two days the log says nothing of it either. Nobody stops one of someone with a role above their own. Whoever is signed in may stop their own. A key goes by its role alone, whoever made it."),
    ]
}

/// A recovery that was stopped.
#[derive(Serialize, ToSchema)]
pub struct RecoveryStopped {
    /// Whom it was for.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    person: Uuid,
}

async fn stop<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let person = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let stopped = call.storage.stop_recovery(&call.by, person, call.now).await;
    stopped.map_err(failed)?;
    Ok(Answer::of(&RecoveryStopped {
        person: person.as_uuid(),
    }))
}

/// A recovery that was started.
#[derive(Serialize, ToSchema)]
pub struct RecoveryStarted {
    /// Whom it is for.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    person: Uuid,
    /// What happens next, and when nothing does. It is the same for everyone.
    note: Note,
}

pub fn needs_mail_server<S>(call: &Call<S>) -> Result<(), Problem> {
    if call.post.has_server() {
        return Ok(());
    }
    Err(Problem::new(
        Code::NoMailServer,
        "Whoever runs Hallkeep has named no mail server, so no link can go out. Nothing was started. An organization's own mail server is never used for this, since an admin could read the link there.",
        "Ask whoever runs Hallkeep to name a mail server with HALLKEEP_MAIL_HOST. Without one they can make a link for an owner with \"hallkeep recover-owner\".",
    ))
}

async fn start<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let person = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    needs_mail_server(&call)?;
    let job = recovery_started(StartedBy {
        organization: call.by.organization(),
        membership: person,
        unless_come: false,
    });
    let now = OffsetDateTime::now_utc();
    let started = call
        .storage
        .start_recovery(&call.by, person, &job, now)
        .await;
    started.map_err(failed)?;
    // Whether they have shown that an address is theirs is for them to know: they can have done so in
    // another organization.
    let note = Note::new(
        "letter_on_its_way",
        "A letter with the link goes to their own address, if they have shown that it is theirs. Whoever has been disabled by whoever runs Hallkeep gets none, and that is not told here.",
        "Ask them to look at their email. If no letter comes, whoever runs Hallkeep has to help: for an owner with \"hallkeep recover-owner\", for anybody else with \"hallkeep vouch\" and their address, and then start this again. Or end their membership and invite them again: every app then takes them for somebody new.",
    );
    Ok(Answer::of(&RecoveryStarted {
        person: person.as_uuid(),
        note,
    }))
}

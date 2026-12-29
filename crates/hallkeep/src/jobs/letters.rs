//! Sending the letter that is sealed with a job (ticket 13).

use hallkeep_core::{
    Invitations, Job, LetterLook, Mail, Mailing, OWN_SERVER_GONE, OrganizationId, OwnMailServer,
    Whose, could_be_a_link,
};
use hallkeep_keys::{
    KeyRing, OpenError, Sealed, TokenHash, TokenKind, mail_password_place, open_letter,
};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::jobs::{NotDone, With};
use crate::mail::{Opened, PATIENT};

/// Nobody gets the link of an invitation that does not work at this moment. `is_counted` when only letters
/// that were counted may go this way.
async fn is_needed(with: &With, job: &Job, is_counted: bool) -> Result<(), NotDone> {
    let Whose::Organization(id) = job.whose else {
        return Ok(());
    };
    let now = OffsetDateTime::now_utc();
    let held_back = with.store.letter_held_back(id, job.id, is_counted, now);
    let held_back = held_back.await.map_err(NotDone::silence)?;
    held_back.map_or(Ok(()), |why| Err(NotDone::gone(why)))
}

pub async fn send(with: &With, job: &Job) -> Result<(), NotDone> {
    is_needed(with, job, true).await?;
    // It opens again with the right key ring, or it never does and is given up with the rest.
    let mail = open_letter(&with.ring, job).map_err(NotDone::silence)?;
    Ok(with.mailer.send(&looking(with, mail).await?).await?)
}

/// The letter of an invitation looks as the page that its link leads to, and is told so by the read that
/// tells that page. No other letter that waits here is of anybody's look.
async fn looking(with: &With, mut mail: Mail) -> Result<Mail, NotDone> {
    let link = mail.link.as_ref();
    let token = link.and_then(|(_, address)| address.rsplit_once("/invitation/"));
    let hash =
        token.and_then(|(_, token)| TokenHash::of_presented(TokenKind::Invitation, token).ok());
    let Some(hash) = hash else {
        return Ok(mail);
    };
    let now = OffsetDateTime::now_utc();
    let invited = with.store.invited(*hash.as_bytes(), now).await;
    let invited = invited.map_err(NotDone::silence)?;
    mail.look = invited.map(|invited| {
        let owner = invited.shown.owner;
        LetterLook {
            title: Some(owner).filter(|title| !could_be_a_link(title)),
            colour: invited.shown.look.colour,
        }
    });
    Ok(mail)
}

/// Through the organization's own mail server and never through the installation's, also when its own was
/// removed a moment ago: the letter was not counted for that one.
pub async fn send_own(with: &With, job: &Job, organization: OrganizationId) -> Result<(), NotDone> {
    let own = with.store.mail_server_of(organization).await;
    let Some(own) = own.map_err(NotDone::silence)? else {
        return Err(NotDone::gone(OWN_SERVER_GONE));
    };
    is_needed(with, job, own.server.login.is_none()).await?;
    let own = opened(&with.ring, organization, own).map_err(NotDone::silence)?;
    let mail = open_letter(&with.ring, job).map_err(NotDone::silence)?;
    let mail = looking(with, mail).await?;
    Ok(with.mailer.send_through(&own, &mail, PATIENT).await?)
}

/// An organization's mail server with its password as it is sent there.
pub fn opened(
    ring: &KeyRing,
    organization: OrganizationId,
    own: OwnMailServer,
) -> Result<Opened, OpenError> {
    let place = mail_password_place(organization);
    let open = |sealed| {
        let password = ring.open(&place, &Sealed::from_bytes(sealed))?;
        let password = std::str::from_utf8(password.expose()).map_err(|_| OpenError::Damaged)?;
        Ok(Zeroizing::new(password.to_owned()))
    };
    let password = own.password.map(|sealed| open(sealed.0));
    Ok(Opened {
        server: own.server,
        password: password.transpose()?,
    })
}

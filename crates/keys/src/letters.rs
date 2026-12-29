//! A letter while it waits to be sent: sealed, in a job.

use hallkeep_core::{AppId, Job, JobId, Mail, NewJob, OrganizationId, Whose, Work};

use crate::{KeyRing, LibraryFailed, OpenError, Place, Purpose, Sealed};

/// A letter to queue, in the transaction of what it is about. It goes through the mail server of
/// whoever runs the installation, whose it ever is.
///
/// Two letters with the same `key` for the same one do not wait beside each other: the first is
/// sent. Without one, each is a letter by itself.
pub fn letter(
    ring: &KeyRing,
    whose: Whose,
    key: Option<String>,
    mail: &Mail,
) -> Result<NewJob, LibraryFailed> {
    let id = JobId::new();
    let written = serde_json::to_vec(mail).map_err(|_| LibraryFailed)?;
    let sealed = ring.seal(&place(whose, id), &written)?;
    Ok(NewJob {
        id,
        whose,
        app: None,
        key: key.unwrap_or_else(|| id.to_string()),
        work: Work::SendMail,
        sealed: Some(sealed.as_bytes().to_vec()),
    })
}

/// The same through the organization's own mail server, which its admins chose and may read. So nothing
/// goes this way about how a person signs in.
pub fn own_letter(
    ring: &KeyRing,
    organization: OrganizationId,
    mail: &Mail,
) -> Result<NewJob, LibraryFailed> {
    let job = letter(ring, Whose::Organization(organization), None, mail)?;
    Ok(NewJob {
        work: Work::SendOwnMail,
        ..job
    })
}

/// Where the password for an organization's own mail server belongs.
pub fn mail_password_place(organization: OrganizationId) -> Place {
    let id = organization.as_uuid();
    Place {
        purpose: Purpose::MailPassword,
        owner: id,
        row: id,
    }
}

/// Where the token for the accounts in an app belongs.
pub fn app_token_place(organization: OrganizationId, app: AppId) -> Place {
    Place {
        purpose: Purpose::AppToken,
        owner: organization.as_uuid(),
        row: app.as_uuid(),
    }
}

/// The letter that waits with this job.
pub fn open_letter(ring: &KeyRing, job: &Job) -> Result<Mail, OpenError> {
    let sealed = job.sealed.clone().ok_or(OpenError::Damaged)?;
    let written = ring.open(&place(job.whose, job.id), &Sealed::from_bytes(sealed))?;
    serde_json::from_slice(written.expose()).map_err(|_| OpenError::Damaged)
}

fn place(whose: Whose, job: JobId) -> Place {
    let row = job.as_uuid();
    let owner = match whose {
        Whose::Organization(organization) => organization.as_uuid(),
        Whose::Person(person) => person.as_uuid(),
        Whose::Nobody => row,
    };
    Place {
        purpose: Purpose::Job,
        owner,
        row,
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Line, OrganizationId, PersonId};
    use time::OffsetDateTime;

    use super::*;

    fn taken(new: NewJob) -> Job {
        Job {
            id: new.id,
            whose: new.whose,
            app: new.app,
            work: new.work,
            sealed: new.sealed,
            attempts: 1,
            refusals: 0,
            unsure: 0,
            created_at: OffsetDateTime::UNIX_EPOCH,
            line: Line {
                name: String::new(),
                kind: String::new(),
                share: String::new(),
                is_failing: false,
                is_our_mail: false,
            },
        }
    }

    #[test]
    fn a_letter_opens_only_as_the_work_of_whoever_it_was_queued_for() {
        let ring = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
        let mail = Mail {
            to: "robin@example.com".to_owned(),
            subject: "Join Northwind Dental".to_owned(),
            text: "Press the link.".to_owned(),
            code: None,
            link: Some(("Join".to_owned(), "https://login.example.com/".to_owned())),
            good_until: None,
            look: None,
        };
        let person = PersonId::new();
        for whose in [
            Whose::Organization(OrganizationId::new()),
            Whose::Person(person),
            Whose::Nobody,
        ] {
            let job = letter(&ring, whose, None, &mail).unwrap();
            let sealed = job.sealed.clone().unwrap();
            assert!(!sealed.windows(5).any(|piece| piece == b"robin"));
            let job = taken(job);
            assert_eq!(open_letter(&ring, &job).unwrap(), mail);
            // Moved to another row, or to someone else.
            for other in [
                Job {
                    id: JobId::new(),
                    ..job.clone()
                },
                Job {
                    whose: Whose::Person(PersonId::new()),
                    ..job.clone()
                },
                Job {
                    sealed: None,
                    ..job.clone()
                },
            ] {
                assert_eq!(open_letter(&ring, &other).err(), Some(OpenError::Damaged));
            }
        }
        let organization = OrganizationId::new();
        let own = own_letter(&ring, organization, &mail).unwrap();
        assert_eq!(own.work, Work::SendOwnMail);
        assert_eq!(own.whose, Whose::Organization(organization));
        assert_eq!(open_letter(&ring, &taken(own)).unwrap(), mail);

        let key = |key: Option<&str>| {
            let job = letter(&ring, Whose::Nobody, key.map(str::to_owned), &mail).unwrap();
            (job.key, job.id)
        };
        assert_eq!(key(Some("code")).0, "code");
        let (own, id) = key(None);
        assert_eq!(own, id.to_string());
    }
}

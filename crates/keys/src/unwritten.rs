//! What waits, sealed, for a letter that is written only when it is sent: the address that somebody
//! typed to get back in, and the six digits of a code.

use hallkeep_core::{Job, JobId, NewJob, OrganizationId, StartedBy, Whose, Work};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{KeyRing, LibraryFailed, OpenError, Place, Purpose, Sealed, Secret, SixDigits};

/// Asks for a recovery link to this address. Whoever queues it does not know whether anyone has it.
pub fn recovery_asked(ring: &KeyRing, address: &str) -> Result<NewJob, LibraryFailed> {
    let id = JobId::new();
    let sealed = ring.seal(&of_job(id), address.as_bytes())?;
    Ok(NewJob {
        id,
        whose: Whose::Nobody,
        app: None,
        key: id.to_string(),
        work: Work::SendRecovery { started: None },
        sealed: Some(sealed.as_bytes().to_vec()),
    })
}

/// The recovery that an admin starts. Two of them for the same person do not wait beside each other.
pub fn recovery_started(started: StartedBy) -> NewJob {
    NewJob {
        id: JobId::new(),
        whose: Whose::Nobody,
        app: None,
        key: format!("recovery {}", started.membership.as_uuid()),
        work: Work::SendRecovery {
            started: Some(started),
        },
        sealed: None,
    }
}

/// The address that waits with a job of [`recovery_asked`].
pub fn address_asked(ring: &KeyRing, job: &Job) -> Result<String, OpenError> {
    let sealed = job.sealed.clone().ok_or(OpenError::Damaged)?;
    let address = ring.open(&of_job(job.id), &Sealed::from_bytes(sealed))?;
    let address = std::str::from_utf8(address.expose());
    address.map(str::to_owned).map_err(|_| OpenError::Damaged)
}

/// What the row of a code keeps.
pub struct OpenedCode {
    /// The digits, and the ids after them.
    kept: Secret,
}

impl OpenedCode {
    const DIGITS: usize = 6;

    pub fn digits(&self) -> &[u8] {
        self.parts().0
    }

    /// The organizations that whoever asked for it says the address to, once the digits are right.
    pub fn says_to(&self) -> Vec<OrganizationId> {
        let ids = self.parts().1.chunks_exact(16);
        let ids = ids.filter_map(|id| Uuid::from_slice(id).ok());
        ids.map(OrganizationId::from_uuid).collect()
    }

    fn parts(&self) -> (&[u8], &[u8]) {
        let kept = self.kept.expose();
        kept.split_at(kept.len().min(Self::DIGITS))
    }
}

/// The digits of the code with this id, as its row keeps them, and whom it says the address to: each id as
/// its 16 bytes, after the digits.
pub fn seal_digits(
    ring: &KeyRing,
    code: Uuid,
    digits: &SixDigits,
    says_to: &[OrganizationId],
) -> Result<Vec<u8>, LibraryFailed> {
    let mut all = Zeroizing::new(digits.expose().as_bytes().to_vec());
    for id in says_to {
        all.extend_from_slice(id.as_uuid().as_bytes());
    }
    let sealed = ring.seal(&of_code(code), &all)?;
    Ok(sealed.as_bytes().to_vec())
}

pub fn open_digits(ring: &KeyRing, code: Uuid, sealed: Vec<u8>) -> Result<OpenedCode, OpenError> {
    let kept = ring.open(&of_code(code), &Sealed::from_bytes(sealed))?;
    Ok(OpenedCode { kept })
}

/// Asks for the code with this id to be sent.
pub fn code_asked(code: Uuid, signs_up: bool) -> NewJob {
    let id = JobId::new();
    NewJob {
        id,
        whose: Whose::Nobody,
        app: None,
        key: id.to_string(),
        work: Work::SendCode { code, signs_up },
        sealed: None,
    }
}

fn of_job(job: JobId) -> Place {
    Place {
        purpose: Purpose::Job,
        owner: job.as_uuid(),
        row: job.as_uuid(),
    }
}

fn of_code(code: Uuid) -> Place {
    Place {
        purpose: Purpose::EmailCode,
        owner: code,
        row: code,
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Line, MembershipId};
    use time::OffsetDateTime;

    use super::*;

    fn ring() -> KeyRing {
        KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap()
    }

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
    fn an_address_waits_sealed_and_names_nobody() {
        let ring = ring();
        let asked = recovery_asked(&ring, "robin@example.com").unwrap();
        // What can be read without the key ring says nothing of whom it is for.
        let seen = format!("{} {:?} {:?}", asked.key, asked.work, asked.whose);
        assert!(!seen.contains("robin"));
        let sealed = asked.sealed.clone().unwrap();
        assert!(!sealed.windows(5).any(|piece| piece == b"robin"));
        let job = taken(asked);
        assert_eq!(address_asked(&ring, &job).unwrap(), "robin@example.com");
        for other in [
            Job {
                id: JobId::new(),
                ..job.clone()
            },
            Job {
                sealed: None,
                ..job.clone()
            },
        ] {
            assert_eq!(address_asked(&ring, &other).err(), Some(OpenError::Damaged));
        }
    }

    #[test]
    fn digits_open_only_as_the_code_they_were_made_for() {
        let (ring, code) = (ring(), Uuid::now_v7());
        let digits = SixDigits::new().unwrap();
        let sealed = seal_digits(&ring, code, &digits, &[]).unwrap();
        let opened = open_digits(&ring, code, sealed.clone()).unwrap();
        assert!(SixDigits::are(digits.expose(), opened.digits()));
        assert_eq!(opened.says_to(), []);
        let moved = open_digits(&ring, Uuid::now_v7(), sealed);
        assert_eq!(moved.err(), Some(OpenError::Damaged));
    }

    #[test]
    fn a_code_keeps_whom_it_says_the_address_to() {
        let (ring, code) = (ring(), Uuid::now_v7());
        let digits = SixDigits::new().unwrap();
        let all: Vec<_> = (0..300).map(|_| OrganizationId::new()).collect();
        let sealed = seal_digits(&ring, code, &digits, &all).unwrap();
        let opened = open_digits(&ring, code, sealed).unwrap();
        assert!(SixDigits::are(digits.expose(), opened.digits()));
        assert_eq!(opened.says_to(), all);
    }

    #[test]
    fn an_admin_who_starts_one_twice_starts_one() {
        let started = StartedBy {
            organization: OrganizationId::new(),
            membership: MembershipId::new(),
            unless_come: false,
        };
        let (one, two) = (recovery_started(started), recovery_started(started));
        assert_eq!(one.key, two.key);
        let other = StartedBy {
            membership: MembershipId::new(),
            ..started
        };
        assert_ne!(one.key, recovery_started(other).key);
    }
}

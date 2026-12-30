//! What a request makes that is shown once, such as a key. Only its hash is kept. When the change waits
//! for a person's word, whoever asked has it already, and it works once the change is made.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use hallkeep_core::{Acting, Actor};
use hallkeep_keys::{RandomToken, TokenKind};

use crate::problem::{Code, Problem};

/// The one secret that a request makes, if it makes any.
#[derive(Clone, Default)]
pub struct Secrets {
    /// Whether an agent asked in so many words for something that lets somebody in, which waits.
    door: Arc<AtomicBool>,
    /// The change waited, and is made now, with nobody there who could be shown anything.
    is_made_again: bool,
    /// The hash of the one that was made when it was asked for.
    before: Option<[u8; 32]>,
    made: Arc<Mutex<Option<Made>>>,
}

#[derive(Clone)]
pub struct Made {
    pub hash: [u8; 32],
    /// None when it was shown before.
    pub shown: Option<String>,
    pub kind: TokenKind,
}

impl Secrets {
    pub fn made_before(hash: Option<[u8; 32]>) -> Self {
        Self {
            is_made_again: true,
            before: hash,
            ..Self::default()
        }
    }

    pub fn make(&self, kind: TokenKind) -> Result<Made, Problem> {
        self.make_within(kind, str::to_owned)
    }

    /// One that is shown as a part of something, such as a link.
    pub fn make_within(
        &self,
        kind: TokenKind,
        shown: impl Fn(&str) -> String,
    ) -> Result<Made, Problem> {
        if let Some(hash) = self.before {
            return Ok(Made {
                hash,
                shown: None,
                kind,
            });
        }
        if self.is_made_again {
            return Err(Problem::new(
                Code::ChangedMeanwhile,
                "Another version of Hallkeep wrote down what was asked for, without the secret that belongs to it. Nobody would ever see the one that is made now.",
                "Say no to it. After that, the agent can ask again.",
            ));
        }
        let token = RandomToken::new(kind).map_err(Problem::failed)?;
        let made = Made {
            hash: *token.hash().as_bytes(),
            shown: Some(shown(token.expose())),
            kind,
        };
        let mut place = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        *place = Some(made.clone());
        Ok(made)
    }

    /// A link that lets somebody in, for whoever is to pass it on. This is the one way to one. A person is
    /// shown it. An agent is not, or it could be that person: `asked` is that it wants it all the same, and
    /// that has to be written in the entry of the change, by which it waits.
    pub fn door(
        &self,
        by: &Acting,
        kind: TokenKind,
        asked: bool,
        link: impl Fn(&str) -> String,
    ) -> Result<Made, Problem> {
        if !matches!(by.actor(), Actor::Agent(_)) {
            return self.make_within(kind, link);
        }
        self.door.store(asked, Ordering::Relaxed);
        if asked {
            return self.make_within(kind, link);
        }
        let token = RandomToken::new(kind).map_err(Problem::failed)?;
        Ok(Made {
            hash: *token.hash().as_bytes(),
            shown: None,
            kind,
        })
    }

    /// Whether an agent may be answered with something that lets somebody in.
    pub fn may_show_a_door(&self) -> bool {
        self.door.load(Ordering::Relaxed)
    }

    /// What was made, for whoever asked, when the change itself has no answer yet.
    pub fn take(&self) -> Option<Made> {
        let mut place = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        place.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an older version kept has no hash beside it. Another secret would take the place of the one that works,
    /// and nobody would ever see it.
    #[test]
    fn nothing_is_made_that_nobody_sees_once_somebody_said_yes() {
        let of_before = Secrets::made_before(None).make(TokenKind::AppSecret);
        assert_eq!(of_before.err().unwrap().code, Code::ChangedMeanwhile);
        let made = Secrets::default().make(TokenKind::AppSecret).unwrap();
        let again = Secrets::made_before(Some(made.hash));
        let again = again.make(TokenKind::AppSecret).unwrap();
        assert_eq!((again.hash, again.shown), (made.hash, None));
    }
}

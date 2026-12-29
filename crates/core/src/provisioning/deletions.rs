//! How many accounts of an app are deleted without anybody's word.

/// Whether the app may be told to delete an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MayDelete {
    /// It is written down that it is told.
    Now,
    /// So many went today that a person has to say yes to this one ([`deletions_in_a_day`]).
    NoRoom,
    /// Something is otherwise than when it was looked at: they have the app again, or the yes was taken back.
    Changed,
}

/// How many of an app with so many accounts are deleted within 24 hours for whoever lost it, before a person says yes to
/// the rest by name: ten, or a fifth of them where that is fewer, but at least three.
///
/// One who leaves is deleted, as the app is set to. That many lose an app at once is as often a group that was removed by
/// mistake, and nothing brings an account back.
pub fn deletions_in_a_day(accounts: u64) -> u64 {
    (accounts / 5).clamp(3, 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_deletions_are_few_in_a_small_app() {
        for (accounts, expected) in [
            (0, 3),
            (4, 3),
            (19, 3),
            (20, 4),
            (49, 9),
            (50, 10),
            (90_000, 10),
        ] {
            assert_eq!(deletions_in_a_day(accounts), expected, "{accounts}");
        }
    }
}

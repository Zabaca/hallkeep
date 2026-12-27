use crate::{TheirApp, TheirGroup, TheirPerson};

/// Something that does not come across, or comes and needs a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub about: About,
    /// What it is called there.
    pub called: String,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    Person(TheirPerson),
    Group(TheirGroup),
    App(TheirApp),
    /// A flow, a source or an outpost.
    Installation,
}

/// What the access to an app rests on there, and Hallkeep cannot judge.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Condition {
    #[error("The policy \"{called}\" ({kind}) decides who can open it.")]
    Policy { called: String, kind: String },
    /// authentik's own answer on who can open the app says nothing of this one.
    #[error("The flow \"{flow}\", which people go through on their way to it, can turn them away.")]
    Flow { flow: String },
    #[error("Access was given until a day, and there is more than one condition.")]
    Ends,
    #[error("A binding has \"{field}\", which this Hallkeep does not know.")]
    Unknown { field: String },
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Why {
    // People.
    #[error("They are disabled there, so they cannot sign in.")]
    Disabled,
    #[error("This is a program and no person.")]
    Program,
    #[error("They have no address that Hallkeep takes.")]
    NoAddress,
    /// Until this is settled the move stops: nobody can say who of them an address stands for.
    #[error("Somebody else there has the same address.")]
    SameAddress { with: Vec<TheirPerson> },

    // Access.
    #[error("Nobody can open it here: {0}")]
    ForNobody(Condition),
    #[error("It was open to everybody there, and is here for those who are there now.")]
    WasOpen,
    #[error("Its rule there is here a list of those who fit it now.")]
    Frozen,
    #[error("Somebody's access to it ends by itself there, so it does not come.")]
    AccessEnds,

    // The connection.
    #[error("It is connected by {0}, which Hallkeep has not.")]
    Connection(String),
    #[error("It has no connection. There it is a link.")]
    Link,
    #[error("Some of its redirect addresses are patterns, which Hallkeep does not take.")]
    Pattern(Vec<String>),
    #[error("Some of its paths are open to everybody there without a sign-in. Here none is.")]
    OpenPaths,
    #[error("The token may not see its secret.")]
    SecretNotSeen,
    #[error("It is told things about people that are worked out by \"{0}\".")]
    ToldMore(String),
    #[error("It has entitlements, which would be roles of the app here.")]
    Entitlements(Vec<String>),

    // The installation.
    #[error("A flow does not come. What people need to sign in is in Hallkeep's rules.")]
    Flow,
    #[error("People sign in there through this other login.")]
    Source,
    #[error("An outpost does not come. A front check does what it did for a proxy.")]
    Outpost,
}

/// Why there is nothing to show. The token is in none of them.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotRead {
    #[error("No authentik answers at this address.")]
    Unreachable,
    #[error("authentik does not take this token.")]
    TokenRefused,
    /// Not merely less to show: what a token cannot see is left out without a word.
    #[error("The token does not see all of: {}.", .0.join(", "))]
    TooFewRights(Vec<String>),
    #[error("This authentik is {0}, which is too old to be read.")]
    TooOld(String),
    #[error("Something changed there while it was read.")]
    Changed,
    #[error("authentik answered something at {0} that Hallkeep cannot read.")]
    Unreadable(String),
}

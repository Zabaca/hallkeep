//! What a caller is told when something was not done: `application/problem+json`, with a code that
//! never changes, what is wrong, and what to do about it. Nothing here holds a secret, or says that
//! something exists which the caller may not see.

use std::collections::BTreeMap;

use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::{
    AN_OWNER_CAN_SAY_SO, ApprovalFailure, Failure, IdsMissing, KeyRefused, LETTERS_TO_ONE_IN_A_DAY,
    MOST_KEYS, MOST_KEYS_OF_AGENT, Missing, NotAllowed, NotForCustomer, Permission, Reason, Role,
    Thing, day_and_time,
};
use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use utoipa::ToSchema;

use crate::plans::words::{called, count};
use crate::route::Parameter;

/// What to do before an app gets a secret with which it would know nobody again.
fn keep_the_ids(ids: IdsMissing) -> String {
    let when = ids.not_before.map_or_else(
        || "If it was there, give".to_owned(),
        |until| {
            format!(
                "If it was there, wait until {}: it was open to another organization a short while ago, and no id is kept for it before. Then give",
                day_and_time(until)
            )
        },
    );
    let told = if ids.told == 0 { "" } else { TOLD_LAST };
    format!("{NEVER_THERE} {when} {KEEP_THE_IDS}{told}")
}

const NEVER_THERE: &str = "If the app was never at the other login server, or is to take everybody for somebody new, send it again with \"without_ids\" as true.";
const KEEP_THE_IDS: &str = "\"hallkeep import authentik people\" with --move once more, with a new yes if that one is over: it keeps the ids of each app that has the short name here that is in its file from there. For an app with another one it keeps none and says nothing: give it that short name first, with \"hallkeep app change\" and --name, or add it from that file.";
/// The same where somebody opened it from here already.
const TOLD_LAST: &str = " Whoever opened it already is known to it as somebody new for as long as it is here, so then add it anew first: \"hallkeep import authentik check\" says how.";

/// Of those whom an app would not know again, who opened it from here before an id was kept.
pub(crate) fn told(ids: IdsMissing) -> String {
    match ids.told {
        0 => String::new(),
        told => format!(" {told} of them opened it from here already, as somebody new."),
    }
}

/// Declares [`Code`] with what each one answers.
macro_rules! codes {
    ($($(#[$doc:meta])* $name:ident $text:literal $status:ident $title:literal,)*) => {
        /// Every code there is. A code never changes, so programs decide by it and not by the words.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
        #[serde(rename_all = "snake_case")]
        pub enum Code {
            $($(#[$doc])* $name,)*
        }

        impl Code {
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$name => $text,)* }
            }

            pub fn status(self) -> StatusCode {
                match self { $(Self::$name => StatusCode::$status,)* }
            }

            pub fn title(self) -> &'static str {
                match self { $(Self::$name => $title,)* }
            }
        }
    };
}

codes! {
    // Who calls.
    NotSignedIn "not_signed_in" UNAUTHORIZED "Nobody is signed in",
    KeyMalformed "key_malformed" UNAUTHORIZED "That is not a whole key",
    KeyUnknown "key_unknown" UNAUTHORIZED "There is no such key",
    KeyEnded "key_ended" UNAUTHORIZED "The key was ended",
    KeyExpired "key_expired" UNAUTHORIZED "The key has expired",
    KeyMakerGone "key_maker_gone" UNAUTHORIZED "Whoever made the key may do nothing here any more",
    SignInMissing "sign_in_missing" UNAUTHORIZED "The session is over",
    SignInMethodMissing "sign_in_method_missing" FORBIDDEN "The organization asks for another way to sign in",
    SecondStepMissing "second_step_missing" FORBIDDEN "The organization asks for a second step",
    PersonDisabled "person_disabled" FORBIDDEN "This person's sign-in is turned off",
    RequestFromElsewhere "request_from_elsewhere" FORBIDDEN "This did not come from Hallkeep's own page",
    NotPermitted "not_permitted" FORBIDDEN "The caller's role does not allow this",
    RoleAboveOwn "role_above_own" FORBIDDEN "This is about a role above the caller's",
    LastOwner "last_owner" CONFLICT "An organization always has an owner",
    OwnRecovery "own_recovery" FORBIDDEN "Nobody starts their own recovery",
    TooManyRequests "too_many_requests" TOO_MANY_REQUESTS "Too many requests",

    // What is asked for.
    RouteNotFound "route_not_found" NOT_FOUND "The API has no such address",
    MethodNotAllowed "method_not_allowed" METHOD_NOT_ALLOWED "This address does not take that method",
    OrganizationNotFound "organization_not_found" NOT_FOUND "There is no such organization here",
    PersonNotFound "person_not_found" NOT_FOUND "There is no such person here",
    GroupNotFound "group_not_found" NOT_FOUND "There is no such group here",
    AppNotFound "app_not_found" NOT_FOUND "There is no such app here",
    AccessNotFound "access_not_found" NOT_FOUND "There is no such access here",
    KeyNotFound "key_not_found" NOT_FOUND "There is no such key here",
    // 13
    InvitationNotFound "invitation_not_found" NOT_FOUND "There is no such invitation here",
    EntryNotFound "entry_not_found" NOT_FOUND "There is no such entry here",
    // 14
    RoleNotFound "role_not_found" NOT_FOUND "The app has no such role",
    OfferNotFound "offer_not_found" NOT_FOUND "There is no such offer here",
    // 16
    PlanNotFound "plan_not_found" NOT_FOUND "There is no such plan here",
    // 17
    AgentNotFound "agent_not_found" NOT_FOUND "There is no such agent here",
    ApprovalNotFound "approval_not_found" NOT_FOUND "There is no such approval here",
    // 18
    SignInNotFound "sign_in_not_found" NOT_FOUND "There is no such sign-in here",
    // 25b
    AccessRequestNotFound "access_request_not_found" NOT_FOUND "There is no such request for access here",
    // 34
    DepartureNotFound "departure_not_found" NOT_FOUND "There is no report on them",
    DepartureNotWritten "departure_not_written" NOT_FOUND "The report on them was not written",
    DepartureLineNotFound "departure_line_not_found" NOT_FOUND "The report has no such line",
    NoLeaveDate "no_leave_date" NOT_FOUND "No date is set on which they leave",
    LeaveDatePassed "leave_date_passed" CONFLICT "The time has come",
    LeaveDateDecided "leave_date_decided" FORBIDDEN "Somebody else set your date",
    OwnAmongOthers "own_among_others" CONFLICT "You are among them",
    SomeRefused "some_refused" CONFLICT "Some of them are refused",
    // 42g
    DomainNotFound "domain_not_found" NOT_FOUND "There is no such domain here",
    DomainForAnybody "domain_for_anybody" UNPROCESSABLE_ENTITY "Nobody has this domain to themselves",
    DomainAddedBefore "domain_added_before" CONFLICT "The organization has this domain already",
    TooManyDomains "too_many_domains" CONFLICT "There are too many domains",
    DomainLookedJustNow "domain_looked_just_now" TOO_MANY_REQUESTS "It was looked at just now",
    DomainLookedOften "domain_looked_often" TOO_MANY_REQUESTS "It was looked at too often",
    DomainNotProven "domain_not_proven" CONFLICT "The domain is not proven",

    // What was sent.
    ContentTypeWrong "content_type_wrong" UNSUPPORTED_MEDIA_TYPE "The body has to be JSON",
    PictureRefused "picture_refused" UNPROCESSABLE_ENTITY "The picture is not taken",
    BodyTooLong "body_too_long" PAYLOAD_TOO_LARGE "The body is too long",
    BodyUnreadable "body_unreadable" BAD_REQUEST "The body is not JSON",
    RequestWrong "request_wrong" UNPROCESSABLE_ENTITY "The request cannot be taken as it is",
    FieldUnknown "field_unknown" UNPROCESSABLE_ENTITY "There is no such field",
    FieldMissing "field_missing" UNPROCESSABLE_ENTITY "A field is missing",
    FieldTwice "field_twice" UNPROCESSABLE_ENTITY "A field was sent twice",
    ValueWrong "value_wrong" UNPROCESSABLE_ENTITY "A value cannot be taken",
    HeaderNotTaken "header_not_taken" UNPROCESSABLE_ENTITY "The header means nothing here",
    TooMuchToRead "too_much_to_read" UNPROCESSABLE_ENTITY "This would take too long to find",

    // What is there already.
    NameTaken "name_taken" CONFLICT "The name is in use",
    AlreadyInGroup "already_in_group" CONFLICT "The person is in the group already",
    NotInGroup "not_in_group" NOT_FOUND "The person is not in the group",
    AlreadyHasAccess "already_has_access" CONFLICT "The access was given before",
    AppIsPublic "app_is_public" CONFLICT "The app has no secret",
    AgentNeedsRole "agent_needs_role" UNPROCESSABLE_ENTITY "A new agent needs a role",
    AgentHasAnotherRole "agent_has_another_role" CONFLICT "The agent has another role",
    OutlivesOwnKey "outlives_own_key" FORBIDDEN "The key would outlive the caller's own",
    TooManyKeys "too_many_keys" CONFLICT "There are too many keys that work",
    VersionOld "version_old" PRECONDITION_FAILED "It was changed since you read it",
    GoesForGood "goes_for_good" CONFLICT "Something goes with it that nobody can make again",
    IdsNotKept "ids_not_kept" CONFLICT "The app would know nobody again",
    RemovedMeanwhile "removed_meanwhile" CONFLICT "Something this names was removed a moment ago",
    IdempotencyKeyReused "idempotency_key_reused" CONFLICT "The Idempotency-Key was used for something else",
    MadeAndRemoved "made_and_removed" CONFLICT "This was done before, and what it made was removed since",

    // Whether Hallkeep can answer.
    NotSetUp "not_set_up" SERVICE_UNAVAILABLE "Hallkeep is not set up yet",
    TookTooLong "took_too_long" SERVICE_UNAVAILABLE "Hallkeep could not answer in time",
    DatabaseUnavailable "database_unavailable" SERVICE_UNAVAILABLE "The database cannot be reached",
    DatabaseBusy "database_busy" SERVICE_UNAVAILABLE "Hallkeep is doing as much as it can",
    DatabaseInterrupted "database_interrupted" SERVICE_UNAVAILABLE "The database went away in the middle",
    Failed "failed" INTERNAL_SERVER_ERROR "Something went wrong in Hallkeep",

    // Each ticket of stage 2 adds its own under its number.
    // 13
    AlreadyMember "already_member" CONFLICT "The address belongs to somebody here",
    AlreadyInvited "already_invited" CONFLICT "The address is invited already",
    InvitationAccepted "invitation_accepted" CONFLICT "The invitation was accepted",
    TooManyInvitations "too_many_invitations" CONFLICT "Too many invitations are open",
    TooManyLetters "too_many_letters" TOO_MANY_REQUESTS "Too many letters were sent",
    NoMailServer "no_mail_server" CONFLICT "There is no mail server to send with",
    NoOwnMailServer "no_own_mail_server" NOT_FOUND "The organization has no mail server of its own",
    PasswordNeededAgain "password_needed_again" UNPROCESSABLE_ENTITY "The mail server's password is needed again",

    // 14
    ExternalIdTaken "external_id_taken" CONFLICT "The outside id is in use",
    // 42
    CustomerNotFound "customer_not_found" NOT_FOUND "The app has no such customer",
    KeyNotOfApp "key_not_of_app" FORBIDDEN "Only a key of the app does this",
    CustomerAppOff "customer_app_off" FORBIDDEN "The app is turned off",
    TheirAdminDecides "their_admin_decides" CONFLICT "An admin there has to let them in",
    AccessThroughGroup "access_through_group" CONFLICT "The access comes through a group",
    TheirIdTaken "their_id_taken" CONFLICT "The app's id for a customer is in use",
    TheirIdIsAnother "their_id_is_another" CONFLICT "The app calls the customer something else by now",
    TheirIdWasAnothers "their_id_was_anothers" CONFLICT "The app called another customer by this id before",
    AlreadyHasRole "already_has_role" CONFLICT "The person has the role already",
    RoleNotHeld "role_not_held" NOT_FOUND "The person does not have the role",
    TooManyExports "too_many_exports" TOO_MANY_REQUESTS "Too many exports of the audit log at once",
    EndedByOwner "ended_by_owner" FORBIDDEN "Only an owner ends an organization",
    RestoreDoneByOwner "restore_done_by_owner" FORBIDDEN "Only an owner says that a restore is done",
    NameRemovedByOwner "name_removed_by_owner" FORBIDDEN "Only an owner takes out a name",
    NotLeftLongEnough "not_left_long_enough" CONFLICT "They have not been gone 30 days",
    AccountStillOpen "account_still_open" CONFLICT "An account of theirs is not closed",
    InvitedAgain "invited_again" CONFLICT "They have an invitation",
    NotItsName "not_its_name" UNPROCESSABLE_ENTITY "This is not its short name",
    OrganizationEnded "organization_ended" CONFLICT "The organization has ended",
    LogShortenedByOwner "log_shortened_by_owner" FORBIDDEN "Only an owner shortens the audit log",
    RulesNobodyMeets "rules_nobody_meets" UNPROCESSABLE_ENTITY "Nobody could sign in by these rules",
    RulesUnreadable "rules_unreadable" CONFLICT "The stored rules cannot be read",
    RulesShutOutMaker "rules_shut_out_maker" CONFLICT "These rules would shut out whoever makes them",
    RulesShutOutOwners "rules_shut_out_owners" CONFLICT "These rules would shut out every owner who counts",
    RulesFirst "rules_first" CONFLICT "The sign-in rules have to be mended first",
    NobodyToOffer "nobody_to_offer" UNPROCESSABLE_ENTITY "There is no organization with this id",
    AlreadyOffered "already_offered" CONFLICT "The app was offered before",
    OfferRefusedLately "offer_refused_lately" CONFLICT "The organization refused an offer a short while ago",
    TooManyOffers "too_many_offers" CONFLICT "Too many offers wait for an answer",
    AlreadyOpen "already_open" CONFLICT "The app is open to the organization already",
    NotOpenHere "not_open_here" CONFLICT "The app is closed to its own organization",
    NotTheCustomersApp "not_the_customers_app" CONFLICT "The invitation cannot give this app",
    OpeningNotFound "opening_not_found" NOT_FOUND "The app is not open to that organization",
    SeveralApps "several_apps" CONFLICT "Several apps have this short name",

    // 15
    FrontCheckNotFound "front_check_not_found" NOT_FOUND "The app has no front check",
    FrontCheckExists "front_check_exists" CONFLICT "The app has a front check",
    HostTaken "host_taken" CONFLICT "The host is in use",

    // 16
    TooManyAppRoles "too_many_app_roles" CONFLICT "The app has too many roles",
    FileWrong "file_wrong" UNPROCESSABLE_ENTITY "The file cannot be taken as it is",
    FileTooLong "file_too_long" UNPROCESSABLE_ENTITY "The file is too long",
    FileNotToml "file_not_toml" UNPROCESSABLE_ENTITY "The file is not TOML",
    SettingUnknown "setting_unknown" UNPROCESSABLE_ENTITY "There is no such setting",
    SettingMissing "setting_missing" UNPROCESSABLE_ENTITY "A setting is missing",
    NamedTwice "named_twice" UNPROCESSABLE_ENTITY "The file names it twice",
    SecretInFile "secret_in_file" UNPROCESSABLE_ENTITY "A secret stands in the file",
    SecretNotSent "secret_not_sent" UNPROCESSABLE_ENTITY "A secret that the file refers to was not sent",
    OtherOrganization "other_organization" UNPROCESSABLE_ENTITY "The file is for another organization",
    SeveralPeople "several_people" UNPROCESSABLE_ENTITY "Several people have this address",
    OwnerByAddress "owner_by_address" UNPROCESSABLE_ENTITY "A new owner has to be named by their id",
    OwnerCameBack "owner_came_back" UNPROCESSABLE_ENTITY "Whoever came back is made an owner by hand",
    GroupGoes "group_goes" UNPROCESSABLE_ENTITY "The plan removes the group",
    SetByAnotherFile "set_by_another_file" CONFLICT "Another file sets this",
    NothingToRename "nothing_to_rename" UNPROCESSABLE_ENTITY "There is nothing with the name before",
    NeverChanges "never_changes" CONFLICT "This never changes",
    PlanApplied "plan_applied" CONFLICT "The plan was applied before",
    PlanOutdated "plan_outdated" CONFLICT "What the plan rests on has changed",
    PlanTooLong "plan_too_long" CONFLICT "The plan takes too long",
    PlanTooLarge "plan_too_large" UNPROCESSABLE_ENTITY "The file is too much for one plan",
    PlansBusy "plans_busy" SERVICE_UNAVAILABLE "Other files are being worked on",

    // 17
    WaitsForApproval "waits_for_approval" CONFLICT "The change waits for a person",
    TooManyWait "too_many_wait" CONFLICT "Too many changes wait for a person",
    NoLongerWaits "no_longer_waits" CONFLICT "It does not wait any more",
    ChangedMeanwhile "changed_meanwhile" CONFLICT "It would do something else by now",
    SignInAgain "sign_in_again" FORBIDDEN "This takes a sign-in from the last minutes",
    ForPeople "for_people" FORBIDDEN "Only a person can do this",
    OtherApps "other_apps" FORBIDDEN "The key is for other apps",

    // 18

    // 41
    HasToKeepApart "has_to_keep_apart" CONFLICT "The app has to keep its customers apart",
    NobodySaysYes "nobody_says_yes" CONFLICT "There would be nobody to say yes",
    SignUpByHand "sign_up_by_hand" CONFLICT "People signing up is turned on by hand here",
    MadeBySigningUp "made_by_signing_up" CONFLICT "The organization was made by signing up",

    // 25b
    OwnRequest "own_request" FORBIDDEN "Nobody answers what they asked for themselves",

    // 32b
    SamlKeyNotFound "saml_key_not_found" NOT_FOUND "There is no such key for SAML here",
    SamlKeyExists "saml_key_exists" CONFLICT "There is a second key for SAML already",
    SamlKeySigns "saml_key_signs" CONFLICT "The key for SAML is in use",
    SamlKeyOver "saml_key_over" CONFLICT "The certificate has ended",
    SamlKeyClosed "saml_key_closed" CONFLICT "The key for SAML does not open",
    SamlKeyNotBegun "saml_key_not_begun" CONFLICT "The key for SAML has signed nothing yet",

    // 32c
    AppNotSaml "app_not_saml" CONFLICT "The app does not use SAML",
    AppNotOidc "app_not_oidc" CONFLICT "The app does not use OpenID Connect",
    SamlAddressTaken "saml_address_taken" CONFLICT "The address belongs to another app",
    SamlPersonIdTaken "saml_person_id_taken" CONFLICT "Somebody else has this id at the app",
    SamlPersonIdWasTaken "saml_person_id_was_taken" CONFLICT "This id at the app belonged to somebody",
    SamlPersonIdElsewhere "saml_person_id_elsewhere" CONFLICT "This id at the app belongs to somebody whom you cannot see",
    SamlIdFixed "saml_id_fixed" CONFLICT "The app keeps its id",
    SamlPersonIdUnfit "saml_person_id_unfit" UNPROCESSABLE_ENTITY "This cannot be an id",

    // 33
    AppNotProvisioned "app_not_provisioned" CONFLICT "Hallkeep does not look after the accounts in the app",
    TokenNeededAgain "token_needed_again" UNPROCESSABLE_ENTITY "The app's token is needed again",
    AddressConnected "address_connected" CONFLICT "Another app is connected at this address",
    AppDoesNotAnswer "app_does_not_answer" CONFLICT "The app does not answer as it should",
    AppProvisioningStopped "app_provisioning_stopped" CONFLICT "Nothing more is asked of the app",
    PreviewOutdated "preview_outdated" CONFLICT "What was shown is not how it is any more",
    QuestionOutdated "question_outdated" CONFLICT "What was asked about an App account is something else by now",
    AnsweredOneByOne "answered_one_by_one" UNPROCESSABLE_ENTITY "These App accounts take a yes each",
    AccountStays "account_stays" CONFLICT "This App account is still in use",

    // 44
    OutsideLoginNotFound "outside_login_not_found" NOT_FOUND "There is no such outside login here",
    OutsideAccountNotFound "outside_account_not_found" NOT_FOUND "This person has no such account",
    OutsideAccountIsYours "outside_account_is_yours" CONFLICT "It is your own account",
    OutsideLoginIsOn "outside_login_is_on" CONFLICT "People sign in by this outside login",
    OutsideLoginRenamed "outside_login_renamed" CONFLICT "The outside login has another title by now",
    OutsideLoginIsOpen "outside_login_is_open" CONFLICT "This outside login is open to customers",
    OutsideLoginIsOff "outside_login_is_off" CONFLICT "This outside login is off",
    OutsideLoginNotForCustomers "outside_login_not_for_customers" UNPROCESSABLE_ENTITY "This outside login is not opened to customers",
    OutsideLoginKindNotTried "outside_login_kind_not_tried" UNPROCESSABLE_ENTITY "This kind of outside login is not opened to customers yet",
    OutsideLoginByOwner "outside_login_by_owner" FORBIDDEN "Only an owner turns an outside login on",
    OutsideLoginNotTried "outside_login_not_tried" CONFLICT "Nobody has tried this outside login as it is now",
    OutsideLoginTriedByAnother "outside_login_tried_by_another" CONFLICT "Whoever turns this outside login on has to have tried it last",
    OutsideLoginNamesAreAddresses "outside_login_names_are_addresses" CONFLICT "This outside login tells people apart by their email address",
    OutsideLoginCertificateDoubted "outside_login_certificate_doubted" CONFLICT "A certificate of this outside login did not sign the last try",
    OutsideLoginSecondStep "outside_login_second_step" CONFLICT "An outside login and a second step do not go together yet",
    NoOwnerLeft "no_owner_left" CONFLICT "No owner could sign in any more",
    OnlyOutsideByOwner "only_outside_by_owner" FORBIDDEN "Only an owner has everybody come through the outside login",
    OnlyOutsideNotReady "only_outside_not_ready" CONFLICT "Not everybody can come through the outside login yet",
    TooManyOutsideLogins "too_many_outside_logins" CONFLICT "The organization has too many outside logins",

    // The end.
}

/// How many things that are wrong with a request are told. The rest are counted.
pub const MOST_FAULTS: usize = 20;

/// One thing that is wrong with what was sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct Fault {
    /// Where it is: a field such as `oidc.redirect_addresses[0]`, or the name of a parameter or a
    /// header. In a configuration file, the setting, such as `apps.wiki.access`.
    #[schema(example = "oidc.redirect_addresses[0]")]
    pub field: String,
    /// In a configuration file, the line where it stands, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub line: Option<u32>,
    /// The place in that line, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub column: Option<u32>,
    pub code: Code,
    /// What is wrong.
    pub detail: String,
    /// What to do about it.
    pub fix: String,
}

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub code: Code,
    pub detail: String,
    pub fix: String,
    pub faults: Vec<Fault>,
    /// After how many seconds to try again.
    pub retry_after: Option<u64>,
    /// What the approval of a change has to do with it. It is never shown as it is.
    pub approval: Option<Box<ApprovalFailure>>,
}

/// An error, as `application/problem+json`. Decide by `code`. `fix` says what to do.
#[derive(Serialize, ToSchema)]
#[schema(title = "Problem", as = Problem, example = json!({
    "type": "about:blank",
    "status": 422,
    "code": "request_wrong",
    "title": "The request cannot be taken as it is",
    "detail": "One thing is wrong with it, and nothing was changed.",
    "fix": "Give an address that begins with https://.",
    "field": "oidc.redirect_addresses[0]",
    "faults": [{
        "field": "oidc.redirect_addresses[0]",
        "code": "value_wrong",
        "detail": "This begins with http://, so a code sent there could be read on the way.",
        "fix": "Give an address that begins with https://."
    }],
    "reference": "7F3K-20QX"
}))]
pub struct ProblemShown {
    #[serde(rename = "type")]
    kind: &'static str,
    /// The status of the answer.
    status: u16,
    code: Code,
    /// The same for every problem with this code.
    title: &'static str,
    /// What is wrong this time.
    detail: String,
    /// What to do about it.
    fix: String,
    /// The one field that is wrong. When there are several, look in `faults`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    field: Option<String>,
    /// Everything that is wrong with what was sent, all at once, up to 20 things.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    faults: Vec<Fault>,
    /// Finds the line in Hallkeep's log.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    reference: Option<String>,
}

impl Fault {
    pub fn new(
        field: impl Into<String>,
        code: Code,
        detail: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            field: field.into(),
            line: None,
            column: None,
            code,
            detail: detail.into(),
            fix: fix.into(),
        }
    }
}

impl From<Fault> for Problem {
    fn from(fault: Fault) -> Self {
        Self::faults(vec![fault])
    }
}

const NOT_PERMITTED_FIX: &str = "Ask for a key with a role that has it, from someone who has that role: a key does no more than whoever made it may now. \"GET /api/v1/me\" says what this caller may do and where.";
const NOT_ANY_MORE: &str =
    "The caller may not do this any more. Its role was changed or taken a moment ago.";
const TRY_AGAIN: &str = "Nothing was changed. Try again in a moment.";

impl Problem {
    pub fn new(code: Code, detail: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
            fix: fix.into(),
            faults: Vec::new(),
            retry_after: None,
            approval: None,
        }
    }

    /// All that is wrong with what was sent. There is at least one.
    pub fn faults(faults: Vec<Fault>) -> Self {
        let count = faults.len();
        Self::first_faults(faults, count)
    }

    /// The first of `count` things that are wrong. Not all are told, because a short request can have
    /// thousands, and the answer would be many times as long.
    pub fn first_faults(mut faults: Vec<Fault>, count: usize) -> Self {
        faults.truncate(MOST_FAULTS);
        let (detail, fix) = match faults.as_slice() {
            [only] if count == 1 => (
                "One thing is wrong with it, and nothing was changed.".to_owned(),
                only.fix.clone(),
            ),
            told if told.len() < count => (
                format!(
                    "{count} things are wrong with it, and nothing was changed. The first {} are in \"faults\".",
                    told.len()
                ),
                "Correct those, and look whether the rest are wrong in the same way. Then send it again."
                    .to_owned(),
            ),
            _ => (
                format!("{count} things are wrong with it, and nothing was changed."),
                "Correct everything in \"faults\", then send it again.".to_owned(),
            ),
        };
        Self {
            faults,
            ..Self::new(Code::RequestWrong, detail, fix)
        }
    }

    /// Something of ours did not work. What it was goes to the log only.
    pub fn failed(error: impl std::fmt::Display) -> Self {
        tracing::error!("the API could not do its work: {error}");
        Self::new(
            Code::Failed,
            "This is a fault in Hallkeep, and nothing you did.",
            "Look whether it was done, then try again. If it goes on, give the reference to whoever runs Hallkeep.",
        )
    }

    /// The same for somebody who is signed in, whom a key does not help. What the store finds when it looks once more
    /// is that their role is another one or that their session is not enough any more, and it does not say which.
    pub fn for_a_person(self) -> Self {
        if self.code != Code::NotPermitted || self.detail != NOT_ANY_MORE {
            return self;
        }
        Self::new(
            Code::NotPermitted,
            "You may not do this any more, and nothing was changed. You were signed out, how you signed in does not count here any more, or your role was changed a moment ago.",
            "Sign in again and try once more. If you still may not, ask an admin or an owner of the organization.",
        )
    }

    pub fn not_permitted(role: Role, permission: Permission) -> Self {
        let has: Vec<_> = Role::ALL
            .into_iter()
            .filter(|role| role.may(permission))
            .map(Role::as_str)
            .collect();
        Self::new(
            Code::NotPermitted,
            format!(
                "This needs the permission {}. The caller's role here is {}, which does not have it. These have it: {}.",
                name_of(permission),
                role.as_str(),
                has.join(", ")
            ),
            NOT_PERMITTED_FIX,
        )
    }

    pub fn not_found(thing: Thing) -> Self {
        if thing == Thing::Plan {
            return Self::new(
                Code::PlanNotFound,
                "The organization has no plan with this id. One is there for an hour, and a new one can have taken its place.",
                "Make it again from the file, with \"POST /api/v1/organizations/{organization}/plans\", and apply that.",
            );
        }
        if thing == Thing::Agent {
            return Self::new(
                Code::AgentNotFound,
                "The organization has no agent with this id, and none that works with this short name.",
                "\"GET /api/v1/organizations/{organization}/keys\" lists every key with its agent. Use the agent's id or name from there.",
            );
        }
        if thing == Thing::AccessRequest {
            return Self::new(
                Code::AccessRequestNotFound,
                "Nobody waits for an answer with this id. It may have been answered a moment ago, or they got in another way, or it is over 30 days old.",
                "\"GET /api/v1/organizations/{organization}/access-requests\" lists who waits, and \"GET /api/v1/organizations/{organization}/audit-log\" says who answered.",
            );
        }
        let (code, what, list) = match thing {
            Thing::Person => (Code::PersonNotFound, "person", "people"),
            Thing::Group => (Code::GroupNotFound, "group", "groups"),
            Thing::App => (Code::AppNotFound, "app", "apps"),
            Thing::Access => (Code::AccessNotFound, "access", "access"),
            Thing::Key => (Code::KeyNotFound, "key", "keys"),
            // 13
            Thing::Invitation => (Code::InvitationNotFound, "invitation", "invitations"),
            // 14
            Thing::Role => (Code::RoleNotFound, "role", "apps/{app}/roles"),
            Thing::Offer => (Code::OfferNotFound, "offer", "offers"),
            // 16
            Thing::Plan => (Code::PlanNotFound, "plan", "plans"),
            // 17
            Thing::Agent => (Code::AgentNotFound, "agent", "agents"),
            Thing::Approval => (Code::ApprovalNotFound, "approval", "approvals"),
            // 18
            Thing::SignIn => (Code::SignInNotFound, "sign-in", "sign-ins"),
            // 25b
            Thing::AccessRequest => (
                Code::AccessRequestNotFound,
                "request for access",
                "access-requests",
            ),
            // 24
            Thing::Entry => (Code::EntryNotFound, "entry in its audit log", "audit-log"),
            // 42
            Thing::Customer => (
                Code::CustomerNotFound,
                "customer of the app",
                "apps/{app}/customers",
            ),
            // 42g
            Thing::Domain => (Code::DomainNotFound, "domain", "domains"),
        };
        let by = match thing {
            Thing::App | Thing::Group | Thing::Role | Thing::Agent => "id or short name",
            Thing::Domain => "name",
            Thing::Person
            | Thing::Access
            | Thing::Key
            | Thing::Invitation
            | Thing::Offer
            | Thing::Plan
            | Thing::Approval
            | Thing::SignIn
            | Thing::AccessRequest
            | Thing::Entry
            | Thing::Customer => "id",
        };
        Self::new(
            code,
            format!("The organization has no {what} with this {by}. It may have been removed."),
            format!(
                "List what there is with \"GET /api/v1/organizations/{{organization}}/{list}\", and use the {by} from there."
            ),
        )
    }

    /// When what is missing was named in this field or parameter, and not in the address.
    pub fn at(self, field: &str) -> Self {
        if self.code.status() != StatusCode::NOT_FOUND {
            return self;
        }
        Fault::new(field, self.code, self.detail, self.fix).as_problem()
    }

    /// Puts what was asked for in the place of the names in braces, such as `{organization}`, so
    /// that what `fix` says to do can be done as it stands.
    pub fn filled_in(mut self, names: &BTreeMap<String, String>) -> Self {
        for (name, value) in names {
            // Anything else was no id and no short name, and is not worth repeating.
            if value.len() <= 63
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            {
                let name = format!("{{{name}}}");
                self.fix = self.fix.replace(&name, value);
                for fault in &mut self.faults {
                    fault.fix = fault.fix.replace(&name, value);
                }
            }
        }
        self
    }

    /// Says how to ask for less, where a route with these parameters can be asked for less.
    pub(crate) fn with_less(mut self, parameters: &[Parameter]) -> Self {
        let takes = |name| parameters.iter().any(|one| one.name == name);
        if self.code == Code::TooMuchToRead {
            let less = match (takes("limit"), takes("from") && takes("until")) {
                (true, true) => {
                    "a shorter time, with \"from\" and \"until\", or a smaller \"limit\""
                }
                (true, false) => "a smaller \"limit\"",
                (false, true) => "a shorter time, with \"from\" and \"until\"",
                (false, false) => return self,
            };
            self.fix = format!(
                "Ask for less at once: {less}. If that does not help, tell whoever runs Hallkeep."
            );
        }
        self
    }

    pub fn into_shown(self, reference: Option<String>) -> ProblemShown {
        let field = match self.faults.as_slice() {
            [only] => Some(only.field.clone()),
            _ => None,
        };
        ProblemShown {
            kind: "about:blank",
            status: self.code.status().as_u16(),
            code: self.code,
            title: self.code.title(),
            detail: self.detail,
            fix: self.fix,
            field,
            faults: self.faults,
            reference,
        }
    }
}

/// The name a permission has in answers.
pub fn name_of(permission: Permission) -> String {
    match serde_json::to_value(permission) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

impl From<KeyRefused> for Problem {
    fn from(refused: KeyRefused) -> Self {
        let (code, detail) = match refused {
            KeyRefused::Unknown => (Code::KeyUnknown, "This server does not know the key."),
            KeyRefused::Ended => (Code::KeyEnded, "Someone ended this key, or its agent."),
            KeyRefused::Expired => (Code::KeyExpired, "The key was good until its end date."),
            KeyRefused::MakerGone => (
                Code::KeyMakerGone,
                "A key does no more than whoever made it may, and they may do nothing in this organization any more.",
            ),
        };
        let fix = match refused {
            KeyRefused::Unknown => {
                "Check that all of the key was copied, and that it is for this server."
            }
            KeyRefused::Ended | KeyRefused::Expired => {
                "Trying again does not help. Ask an admin of the organization for a new key."
            }
            KeyRefused::MakerGone => {
                "Trying again does not help. Someone else, who is an admin of the organization, has to make a new key for the agent."
            }
        };
        Self::new(code, detail, fix)
    }
}

impl From<NotAllowed> for Problem {
    fn from(why: NotAllowed) -> Self {
        match why {
            NotAllowed::Permission => {
                Self::new(Code::NotPermitted, NOT_ANY_MORE, NOT_PERMITTED_FIX)
            }
            NotAllowed::AboveOwnRole => Self::new(
                Code::RoleAboveOwn,
                "Nobody can hand out, change or take away a role above their own, nor decide over what is somebody's who has a higher role, or had one when they left.",
                "Choose a role up to your own, or ask someone who has the higher one. Where somebody left so long ago that the log no longer says which role they had, ask an owner.",
            ),
            NotAllowed::LastOwner => Self::new(
                Code::LastOwner,
                "This is the last owner who counts as able to sign in by the organization's rules, and there is always one.",
                format!(
                    "Make someone else an owner first, who has what the sign-in rules ask for. If there is another owner, they have to add it, such as a passkey. Where everybody comes through the outside login, it has to be an owner who is named in these rules and has a passkey. {AN_OWNER_CAN_SAY_SO}"
                ),
            ),
            NotAllowed::OwnRecovery => Self::new(
                Code::OwnRecovery,
                "Starting a recovery says that someone else knows the person, and takes the place of their second step. A key counts as whoever made it, and what an agent asks for also as whoever says yes to it.",
                "Ask another admin of the organization to start it. If there is none, whoever runs Hallkeep can make a link for an owner with \"hallkeep recover-owner\".",
            ),
        }
    }
}

impl From<Reason> for Problem {
    /// Why a person may not act in an organization. That they are no member of it is not said here:
    /// for them the organization is not there.
    fn from(reason: Reason) -> Self {
        let (code, fix) = match &reason {
            Reason::ProofMissing(Missing::SignIn) => (
                Code::SignInMissing,
                "Sign in at Hallkeep's own address, then send this again.",
            ),
            Reason::ProofMissing(Missing::Method(_)) => (
                Code::SignInMethodMissing,
                "Sign in again in a way the organization accepts.",
            ),
            Reason::ProofMissing(Missing::SecondStep) => {
                (Code::SecondStepMissing, "Complete a second step.")
            }
            Reason::Disabled => (
                Code::PersonDisabled,
                "Whoever runs Hallkeep can turn it on again.",
            ),
            // To say that another way to sign in is needed would say that they belong there.
            Reason::ProofMissing(Missing::AnotherWay)
            | Reason::AppOff
            | Reason::NotAMember
            | Reason::Ended
            | Reason::NoAccess => {
                return Self::no_organization();
            }
        };
        Self::new(code, reason.to_string(), fix)
    }
}

impl Problem {
    pub fn no_organization() -> Self {
        Self::new(
            Code::OrganizationNotFound,
            "There is no organization with this id or short name that this caller can see.",
            "\"GET /api/v1/me\" lists the organizations this caller can use, with their ids and short names.",
        )
    }
}

impl From<NotForCustomer> for Problem {
    fn from(refused: NotForCustomer) -> Self {
        let (code, fix) = match refused {
            NotForCustomer::Key(why) => return why.into(),
            NotForCustomer::NotOfApp => (
                Code::KeyNotOfApp,
                "Send it with a key that names the app: \"hallkeep key create\" with \"--app\". A person does this in the console, at the customer.",
            ),
            NotForCustomer::NoCustomer => (
                Code::CustomerNotFound,
                "\"GET /api/v1/organizations/{organization}/apps/{app}/customers\" lists the app's customers, with a key that reads the organization.",
            ),
            NotForCustomer::AppOff => (
                Code::CustomerAppOff,
                "An admin of the app's organization turns it on.",
            ),
        };
        Self::new(code, refused.to_string(), fix)
    }
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NotAll(refused) => crate::departures::some_refused(&[], refused),
            Failure::NotFound(thing) => Self::not_found(thing),
            Failure::NotAllowed(why) => why.into(),
            Failure::NameTaken => Fault::new(
                "name",
                Code::NameTaken,
                "Something of this kind in the organization has this name already.",
                "Choose another name, or change the one that is there.",
            )
            .as_problem(),
            Failure::TheirIdTaken => Fault::new(
                "their_id",
                Code::TheirIdTaken,
                "Another customer of this app has this their_id already. Nothing was changed.",
                "\"GET /api/v1/organizations/{organization}/apps/{app}/customers?their_id=...\" shows which one. Give another, or take it from that one first.",
            )
            .as_problem(),
            Failure::TheirAdminDecides => Self::new(
                Code::TheirAdminDecides,
                "An admin there has to let them in. Nothing was changed.",
                "Ask an admin of the customer to invite them, or to give them the app.",
            ),
            Failure::AccessThroughGroup => Self::new(
                Code::AccessThroughGroup,
                "They have the app through a group of the customer, which an app's key does not change. Nothing was changed.",
                "Ask an admin of the customer to take them out of the group, or to take the app from the group.",
            ),
            Failure::TheirIdIsAnother => Fault::new(
                "in_place_of",
                Code::TheirIdIsAnother,
                "The app calls this customer something else than \"in_place_of\" says. Nothing was changed.",
                "\"GET /api/v1/organizations/{organization}/apps/{app}/customers\" shows what it is called now. See whether your change still fits, and send that as \"in_place_of\".",
            )
            .as_problem(),
            Failure::TheirIdWasAnothers(had) => {
                let whose = crate::approvals::words::whose(&had, |title| format!("\"{title}\""));
                Fault::new(
                    "had_by",
                    Code::TheirIdWasAnothers,
                    format!("The app called {whose} by this \"their_id\" before, and would find under it what it keeps of them. Nothing was changed."),
                    format!("If it is this customer's from now on, send the same again with \"had_by\": \"{}\".", had.customer),
                )
                .as_problem()
            }
            Failure::CustomerAppOff => Self::new(
                Code::CustomerAppOff,
                "The app is turned off, so nobody could open it. Nothing was changed.",
                "An admin of the app's organization turns it on, with \"enabled\": true.",
            ),
            Failure::AlreadyInGroup => Self::new(
                Code::AlreadyInGroup,
                "The person is in the group already. Nothing was changed.",
                "There is nothing left to do.",
            ),
            Failure::NotInGroup => Self::new(
                Code::NotInGroup,
                "The person is not in the group. Nothing was changed.",
                "There is nothing to take away. \"GET /api/v1/organizations/{organization}/groups/{group}/members\" lists who is in it.",
            ),
            Failure::AlreadyHasAccess => Self::new(
                Code::AlreadyHasAccess,
                "This person or group was given access to this app before. Nothing was changed.",
                "There is nothing left to do.",
            ),
            Failure::AppIsPublic => Self::new(
                Code::AppIsPublic,
                "The app was added as one that cannot keep a secret, so it has none and uses PKCE.",
                "Connect it without a secret. If it can keep one, remove it and add it again without \"public\".",
            ),
            Failure::AppUsesSaml => Self::new(
                Code::AppNotOidc,
                "The app signs people in with SAML, and this belongs to OpenID Connect: it has no client id, no secret and no front check.",
                "Read the app to see how it is connected. To connect it with OpenID Connect, add it again under another name.",
            ),
            Failure::PublicNeedsPkce => Fault::new(
                "oidc.pkce_required",
                Code::ValueWrong,
                "An app without a secret has nothing but PKCE to show that it is the one that asked.",
                "Leave this true.",
            )
            .into(),
            Failure::AgentNeedsRole => Fault::new(
                "role",
                Code::AgentNeedsRole,
                "There is no agent with this name yet, so the key would be for a new one.",
                "Say its role: auditor, admin or owner. If the agent is there, check its name in \"GET /api/v1/organizations/{organization}/keys\".",
            )
            .as_problem(),
            Failure::AgentHasRole(role) => Fault::new(
                "role",
                Code::AgentHasAnotherRole,
                format!(
                    "There is an agent with this name, and its role is {}. A key does not change that.",
                    role.as_str()
                ),
                "Leave the role out to give this agent another key, or choose another name to make a new agent.",
            )
            .as_problem(),
            Failure::OutlivesOwnKey(end) => {
                let left = (end - OffsetDateTime::now_utc()).whole_days();
                let shorter = if left > 0 {
                    format!(", or give at most {left}")
                } else {
                    String::new()
                };
                let end = end.replace_nanosecond(0).unwrap_or(end);
                Fault::new(
                    "expires_in_days",
                    Code::OutlivesOwnKey,
                    format!(
                        "The caller's own key ends at {}, and a key cannot make one that works longer than itself. No key was made.",
                        end.format(&Rfc3339).unwrap_or_default()
                    ),
                    format!(
                        "Leave this out, and the new key ends with yours{shorter}. For one that works longer, ask an admin of the organization to make it."
                    ),
                )
                .as_problem()
            }
            Failure::VersionOld(now) => Self::new(
                Code::VersionOld,
                format!("It is at version {now} now. Nothing was changed."),
                format!(
                    "Read it again, see whether your change still fits, and send that with If-Match: \"{now}\"."
                ),
            ),
            Failure::GoesForGood(goes) => Self::new(
                Code::GoesForGood,
                format!("Nothing was removed.{}", crate::approvals::words::lost(&goes)),
                format!(
                    "If that is what you want, send it again with \"for_good={}\".",
                    crate::log::kinds_of(&goes)
                ),
            ),
            Failure::IdsNotKept(app, ids) => Self::new(
                Code::IdsNotKept,
                format!(
                    "{} from another login server{}, and no id is kept by which it knows them.{} With a new login it would take each of them for somebody new, or let nobody in. No secret was made or changed.",
                    count(ids.of, "person came", "people came"),
                    match (ids.before_access, called(&app.title, &app.name)) {
                        (true, app) => format!(". Nobody has access to {app} yet"),
                        (false, app) if ids.of == 1 => format!(" and has access to {app}"),
                        (false, app) => format!(" and have access to {app}"),
                    },
                    told(ids),
                ),
                keep_the_ids(ids),
            ),
            Failure::Gone => Self::new(
                Code::RemovedMeanwhile,
                "Nothing was changed.",
                "Read what is there now, then decide again.",
            ),
            Failure::TooManyKeys => Self::new(
                Code::TooManyKeys,
                format!("The organization has {MOST_KEYS} keys that work, which is the most there can be. No key was made."),
                "End keys that nobody needs. \"GET /api/v1/organizations/{organization}/keys\" lists them, with when each was used last.",
            ),
            Failure::AgentHasTooManyKeys => Fault::new(
                "agent",
                Code::TooManyKeys,
                format!("This agent has {MOST_KEYS_OF_AGENT} keys that work, which is the most there can be. No key was made."),
                "End those it does not use any more, or choose another name to make a new agent. \"GET /api/v1/organizations/{organization}/keys\" lists them, with when each was used last.",
            )
            .as_problem(),
            Failure::TooManyRecoveries => Self {
                retry_after: Some(60 * 60),
                ..Self::new(
                    Code::TooManyLetters,
                    format!("{LETTERS_TO_ONE_IN_A_DAY} letters were asked for within a day for this person, which is the most there can be. No recovery was started."),
                    "Ask them to look for the letter where unwanted mail goes, and go on tomorrow. If nothing comes, whoever runs Hallkeep can make a link for an owner with \"hallkeep recover-owner\".",
                )
            },
            Failure::TooMuchToRead => Self::new(
                Code::TooMuchToRead,
                "It took too long, so Hallkeep stopped looking. Nothing is wrong with what was asked.",
                "Try again in a moment. If it goes on, tell whoever runs Hallkeep.",
            ),
            Failure::OnceReused => Fault::new(
                "Idempotency-Key",
                Code::IdempotencyKeyReused,
                "This caller sent the same key within the last day with a different request. Nothing was done.",
                "Make a new key for each new thing. Use one again only to repeat the very same request.",
            )
            .as_problem(),
            Failure::OnceGone => Self::new(
                Code::MadeAndRemoved,
                "The same request was done before. Nothing was done now.",
                "To make it again, send it with a new Idempotency-Key.",
            ),
            Failure::Invalid(rule) => Self::new(
                Code::ValueWrong,
                format!("A value breaks the rule {rule}. Nothing was changed."),
                "Look at the values you sent: names, titles and addresses have limits, which the description at /api/openapi.json gives.",
            ),
            Failure::Unavailable => Self {
                retry_after: Some(5),
                ..Self::new(
                    Code::DatabaseUnavailable,
                    "Hallkeep could not reach its database.",
                    TRY_AGAIN,
                )
            },
            Failure::Busy => Self {
                retry_after: Some(5),
                ..Self::new(
                    Code::DatabaseBusy,
                    "Every connection to the database was in use.",
                    TRY_AGAIN,
                )
            },
            Failure::Interrupted => Self::new(
                Code::DatabaseInterrupted,
                "The connection was lost while this was being saved, so it may or may not have been done.",
                "Look whether it was done before you send it again. With the same Idempotency-Key, sending it again is safe.",
            ),
            Failure::Fault => Self::failed("the store refused what it was asked"),
            Failure::Invitation(why) => why.into(),
            Failure::Mail(why) => why.into(),
            Failure::Organization(why) => why.into(),
            Failure::FrontCheck(why) => why.into(),
            Failure::Plan(why) => why.into(),
            Failure::Approval(why) => why.into(),
            Failure::Explain(why) => why.into(),
            Failure::Asking(why) => why.into(),
            Failure::SamlKey(why) => why.into(),
            Failure::Saml(why) => why.into(),
            Failure::Provisioning(why) => why.into(),
            Failure::OutsideLogin(why) => why.into(),
            Failure::SignUp(why) => why.into(),
            Failure::Domain(why) => why.into(),
        }
    }
}

impl Fault {
    /// A problem that has a code of its own and is still about one field.
    pub fn as_problem(self) -> Problem {
        Problem {
            faults: vec![self.clone()],
            ..Problem::new(self.code, self.detail, self.fix)
        }
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let (code, retry_after) = (self.code, self.retry_after);
        let reference = hallkeep_keys::new_reference().ok();
        tracing::info!(reference, code = code.as_str(), "the API refused a request");
        let shown = self.into_shown(reference);
        let body = serde_json::to_string(&shown).unwrap_or_default();
        let mut response = (code.status(), body).into_response();
        let headers = response.headers_mut();
        let json = HeaderValue::from_static("application/problem+json");
        headers.insert(header::CONTENT_TYPE, json);
        if code.status() == StatusCode::UNAUTHORIZED {
            let bearer = HeaderValue::from_static("Bearer realm=\"hallkeep\"");
            headers.insert(header::WWW_AUTHENTICATE, bearer);
        }
        if let Some(seconds) = retry_after {
            headers.insert(HeaderName::from_static("retry-after"), seconds.into());
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::InvitationFailure;
    use time::Duration;

    use super::*;

    /// A key does not help whoever is signed in, and a sign-in does not help an agent.
    #[test]
    fn a_person_whom_the_last_look_refuses_is_told_to_sign_in_again() {
        let refused = || Problem::from(NotAllowed::Permission);
        let to_person = refused().for_a_person();
        assert_eq!(to_person.code, Code::NotPermitted);
        assert!(
            to_person.fix.starts_with("Sign in again"),
            "{}",
            to_person.fix
        );
        assert!(!to_person.fix.contains("key"), "{}", to_person.fix);
        assert!(refused().fix.starts_with("Ask for a key"));
        let other = || Problem::not_permitted(Role::Member, Permission::ManageApps);
        assert_eq!(other().for_a_person().detail, other().detail);
    }

    /// Whoever owns an organization that they made by signing up did nothing wrong when the others have used up what
    /// there is, so that is said, with when to try again and what helps until then.
    #[test]
    fn a_letter_that_is_held_back_says_when_the_next_can_go() {
        let of = |why| Problem::from(Failure::Invitation(why));
        let all = of(InvitationFailure::TooManyLettersOfAll(Duration::seconds(
            172,
        )));
        assert_eq!(all.retry_after, Some(173));
        for part in ["Nothing is wrong", "Nobody was invited", "in 3 minutes."] {
            assert!(all.detail.contains(part), "{part}: {}", all.detail);
        }
        let own = of(InvitationFailure::TooManyLettersOfOwn(125));
        assert!(own.detail.contains("125 letters"), "{}", own.detail);
        for one in [all, own] {
            assert_eq!(one.code, Code::TooManyLetters);
            assert!(one.fix.contains("hand_me_the_link"), "{}", one.fix);
        }
    }
}

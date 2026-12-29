/** What a kind of entry is: the title of one, the word that filters by it, one of them and many. */
export interface Kind {
  title: string;
  /** Only for a kind that can be looked for by what it counts. */
  look?: { word: string; one: string; many: string };
  /**
   * Words that stand in its lines and in none of the above: what its sentence names by a value, such as
   * a role, and what the API says of a kind that has no sentence here.
   */
  also?: string;
}

const sought = (title: string, word: string, one: string, many: string, also?: string): Kind => ({
  title,
  look: { word, one, many },
  ...(also === undefined ? {} : { also }),
});

const told = (title: string, also?: string): Kind => ({
  title,
  ...(also === undefined ? {} : { also }),
});

const ROLES = "member helper auditor admin owner";

export const kinds: Record<string, Kind> = {
  app_opened: sought(
    "Someone was let in to an app",
    "sign-ins to apps",
    "sign-in to an app",
    "sign-ins to apps",
  ),
  app_refused: sought(
    "Someone was not let in to an app",
    "refusals at apps",
    "refusal at an app",
    "refusals at apps",
  ),
  sign_in_refused: sought(
    "A sign-in was refused",
    "refused sign-ins",
    "refused sign-in",
    "refused sign-ins",
  ),
  tries_refused: sought(
    "Too many tries were turned away",
    "too many tries",
    "time too many tries were turned away",
    "times too many tries were turned away",
  ),
  invitation_made: sought("Someone was invited", "invitations", "invitation", "invitations", ROLES),
  invitation_accepted: sought(
    "Someone joined",
    "people who joined",
    "person who joined",
    "people who joined",
  ),
  membership_ended: sought(
    "A membership ended",
    "people who left",
    "membership that ended",
    "memberships that ended",
  ),
  member_changed: sought(
    "A name or address was changed",
    "names and addresses",
    "change of a name or address",
    "changes of names and addresses",
  ),
  role_given: sought("A role was given", "roles given", "role given", "roles given", ROLES),
  role_taken: sought("A role was taken", "roles taken", "role taken", "roles taken", ROLES),
  recovery_started: sought(
    "A recovery was started",
    "recoveries",
    "recovery started",
    "recoveries started",
  ),
  group_added: sought("A group was added", "groups added", "group added", "groups added"),
  group_removed: sought("A group was removed", "groups removed", "group removed", "groups removed"),
  group_member_added: sought(
    "Someone was put in a group",
    "put in a group",
    "time someone was put in a group",
    "times someone was put in a group",
  ),
  group_member_removed: sought(
    "Someone was taken out of a group",
    "taken out of a group",
    "time someone was taken out of a group",
    "times someone was taken out of a group",
  ),
  app_added: sought("An app was added", "apps added", "app added", "apps added"),
  app_changed: sought(
    "An app was changed",
    "changes of apps",
    "change of an app",
    "changes of apps",
  ),
  app_removed: sought("An app was removed", "apps removed", "app removed", "apps removed"),
  access_given: sought(
    "Access was given",
    "access given",
    "time access was given",
    "times access was given",
  ),
  access_taken: sought(
    "Access was taken",
    "access taken",
    "time access was taken",
    "times access was taken",
  ),
  app_secret_made: sought(
    "An app got a new secret",
    "new secrets",
    "new secret of an app",
    "new secrets of apps",
  ),
  agent_added: sought("An agent was added", "agents added", "agent added", "agents added", ROLES),
  key_made: sought("A key was made", "keys made", "key made", "keys made"),
  key_ended: sought("A key was ended", "keys ended", "key ended", "keys ended"),
  sign_in_rules_changed: sought(
    "The sign-in rules were changed",
    "sign-in rules",
    "change of the sign-in rules",
    "changes of the sign-in rules",
  ),
  organization_changed: sought(
    "The organization was changed",
    "the organization",
    "change of the organization",
    "changes of the organization",
  ),
  mail_settings_changed: sought(
    "The mail server was changed",
    "mail server",
    "change of the mail server",
    "changes of the mail server",
  ),
  plan_applied: sought(
    "A configuration file was applied",
    "configuration files",
    "configuration file applied",
    "configuration files applied",
  ),
  session_started: told("Someone signed in"),
  session_stepped_up: told("Someone proved more"),
  session_ended: told("A session ended"),
  passkey_added: told("A passkey was added"),
  organization_made: told("An organization was made", "customer"),
  signed_up: told("Someone signed up to an app", "joined"),
  recovery_link_made: told("A recovery link was made"),
  app_request_refused: told("An app asked wrongly"),
  ring_key_added: told("A ring key was added"),
  signing_key_added: told("A signing key was added"),
  signing_key_activated: told("A signing key began to sign"),
  signing_key_retired: told("A signing key was retired"),
  signing_key_removed: told("A signing key was removed"),
  app_signed_out: told("A sign-in to an app ended"),
  refresh_replayed: told("A used token came again"),
  sign_out_not_told: told("An app could not be told of a sign-out"),
  passkey_removed: told("A passkey was removed"),
  password_set: told("A password was set"),
  password_removed: told("A password was removed"),
  second_step_set: told("A second step was set up"),
  second_step_removed: told("A second step was removed"),
  recovery_codes_made: told("Recovery codes were made"),
  recovery_codes_removed: told("Recovery codes stopped working"),
  signed_out_elsewhere: told("Other sessions were ended"),
  recovery_stopped: told("A recovery was stopped"),
  recovered: told("Someone got back in"),
  invitation_ended: told("An invitation was ended"),
  address_vouched: told("An address was vouched for"),
  address_taken_back: told("An address was taken back"),
  address_given_up: told("An address was given up"),
  mail_settings_removed: told("The mail server was removed"),
  group_changed: told("A group was changed"),
  app_role_added: told("A role was added to an app"),
  app_role_changed: told("A role of an app was changed"),
  app_role_removed: told("A role of an app was removed"),
  app_offered: told("An app was offered"),
  app_offer_answered: told("An offer was answered"),
  app_closed_to: told("An app was closed to an organization"),
  sign_up_turned_on: told("People were let sign up to an app"),
  sign_up_turned_off: told("Signing up to an app was stopped"),
  front_check_added: told("A front check was added"),
  front_check_changed: told("A front check was changed"),
  front_check_ended: told("A front check was ended"),
  proxy_key_made: told("A proxy got a new key"),
  host_freed: told("A host was freed"),
  approval_asked: told("A yes was asked for", `asked for an approval ${ROLES}`),
  approval_answered: told("A yes or no was given", "approved refused allowed answered"),
  agent_ended: told("An agent was ended"),
  saml_key_added: told("A key for SAML was added"),
  saml_key_activated: told("Another key for SAML began to sign"),
  saml_key_ended: told("A key for SAML was ended"),
  saml_person_id_changed: told("Who someone is in an app was changed"),
  move_agreed: told("A move from another login server got a yes"),
  member_brought: told("Someone was brought from another login server"),
  brought_password_ended: told("A password from another login server ended unused"),
  app_person_id_kept: told("Who someone is in an app was kept"),
  saml_answer_too_long: told("An app would be told too much of someone", "could not open too long"),
  saml_name_refused: told("An app knows someone else by the same name", "could not open same name"),
  saml_id_shared: told("An app can be taken for another", "same id address account"),
  accounts_agreed: told("The accounts in an app got a yes", "provisioning scim preview deleted"),
  account_answered: told(
    "Someone's account in an app got a yes",
    "provisioning scim whose taken over closed deleted",
  ),
  account_deletion_sent: told(
    "An app was told to delete an account",
    "provisioning scim left removed",
  ),
};

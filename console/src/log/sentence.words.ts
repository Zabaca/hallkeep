import type { components } from "../api/schema.ts";

type Kind = components["schemas"]["AuditEntry"]["kind"];

/*
 * What someone did, after their name. What stands in braces is a name or a word from the entry's
 * details. A kind that is not here is told in the API's own sentence.
 */
export const words: {
  told: Partial<Record<Kind, string>>;
  you: string;
  operator: string;
  system: string;
  someone: string;
  /** What a setting of an app is called, by its name in the API. */
  settings: Record<string, string>;
  and: string;
  /** Why an app did not open, by the API's word for it. */
  reasons: Record<string, string>;
} = {
  told: {
    organization_made: "made {organization}",
    recovery_link_made: "made a link with which {owner} can add a new passkey",
    app_opened: "opened {app}",
    app_refused: "was not let in to {app}{reason}",
    role_given: "gave {to} the role {role}",
    role_taken: "took the role {role} from {from}",
    membership_ended: "ended the membership of {member}",
    group_added: "added the group {group}",
    group_removed: "removed the group {group} and the access it had",
    group_member_added: "put {member} in {group}",
    group_member_removed: "took {member} out of {group}",
    app_added: "added the app {app}",
    app_changed: "changed {changes} of {app}",
    app_removed: "removed the app {app} and all access to it",
    app_secret_made: "made a new secret for {app}, and the one before stopped working",
    access_given: "gave {to} access to {app}",
    access_taken: "took access to {app} from {from}",
    agent_added: "added the agent {agent} with the role {role}",
    key_made: "made a key for {agent}",
    key_ended: "ended a key of {agent}",
  },
  you: "You",
  operator: "Whoever runs Hallkeep",
  system: "Hallkeep",
  someone: "Someone",
  settings: {
    name: "the short name",
    title: "the title",
    enabled: "whether anyone can open it",
    "oidc.redirect_addresses": "where people are sent after signing in",
    "oidc.logout_addresses": "where people are sent after signing out",
    "oidc.pkce_required": "whether PKCE is needed",
    "oidc.groups_in_id_token": "whether the ID token names groups and roles",
  },
  and: " and ",
  reasons: {
    person_disabled: "their sign-in is turned off",
    app_off: "the app is turned off",
    not_a_member: "they are not a member here",
    membership_ended: "their membership has ended",
    no_access: "they were not given access",
    sign_in_missing: "they had to sign in again",
    another_way_missing: "they had to sign in another way",
    sign_in_method_missing: "they had to sign in with a method that is asked for here",
    second_step_missing: "a second step is asked for here",
  },
};

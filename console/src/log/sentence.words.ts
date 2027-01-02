/*
 * Around what someone did. What they did is in the `told` of the area that it is about; here is only
 * what is about none.
 */
export const words = {
  told: {
    organization_made: "made {organization}{for_app}",
    organization_ended: "ended {organization}",
    organization_brought_back: "brought {organization} back",
    database_restored: "said that the database was restored from a backup",
    restore_looked_through: "said that all was looked at after the restore",
    recovery_link_made: "made a link with which {owner} can add a new passkey",
  },
  you: "You",
  operator: "Whoever runs Hallkeep",
  system: "Hallkeep",
  someone: "Someone",
  /** After an organization that was made for an app, before the app. */
  forApp: " as a customer of ",
  theAgent: "The agent",
  yourself: "yourself",
  themselves: "themselves",
  and: " and ",
  /** After what an agent did that waited for a yes, with who gave it. */
  allowedBy: ", allowed by ",
  /** In a customer's log, that the app's own key did it, which is no agent there. */
  byKey: (app: string) => `, by the key of the app ${app}`,
  /** After their name: whoever reads this to somebody else needs the name. */
  markedYou: " (you)",
  /** Why an app did not open, by the API's word for it. */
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
  } as Record<string, string>,
} as const;

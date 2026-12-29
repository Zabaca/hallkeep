/** What is loaded before any of this area is opened, so it is short. */
export const words = {
  people: "People",
  person: "Person",
  adding: "Add someone",
  otherWords: "new invite invitation colleague user create",
  invitation: "Invitation",
  leaving: "Leaving",
  notCome: "Who has not come yet",
  isLeaving: (name: string) => `${name} is leaving`,
  told: {
    role_given: "gave {to} the role {role}",
    role_taken: "took the role {role} from {from}",
    membership_ended: "ended the membership of {member}",
    recovery_started: "started a recovery for {member}",
    recovery_stopped: "stopped the recovery of {member}",
  },
  fixes: {
    person_not_found: "They may have left meanwhile. Find them again by their name.",
    invitation_not_found: "It may have been ended or sent again meanwhile. Look in People.",
    invitation_accepted: "They have joined meanwhile. Look for them in People.",
    already_member: "Open them in People. To give them more, put them in a group.",
    already_invited: "Open the invitation that is there, and send it again or make a new link.",
    last_owner:
      "Make somebody else an owner first: open them in People, then Advanced. After that, try this again. An owner who has not yet said that an address is theirs does not count by it. Where that is all that is missing, it is enough that they sign in and say so.",
    own_recovery: "Ask another admin to start it for you.",
    no_mail_server: "Whoever runs Hallkeep has to name a mail server first.",
    role_above_own: "Ask an owner to do it.",
    too_many_invitations: "End some invitations that nobody will use, then try again.",
    too_many_letters: "Wait a day, or make links and pass them on yourself.",
    departure_not_written: "The audit log has what they were given and which apps they opened.",
  },
} as const;

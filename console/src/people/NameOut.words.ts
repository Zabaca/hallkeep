export const words = {
  title: "Their name and address",
  /** The page of somebody whose name is taken out. */
  gone: "Somebody who left",
  taken: (when: string) => `Their name and address were taken out ${when}.`,
  for: "For somebody who asks for their data to be gone.",
  from: (day: string) =>
    `Their name and address can be taken out from ${day}, 30 days after they left.`,
  open: (name: string) => `Take out the name of ${name}`,
  ask: (name: string) => `Take out the name and address of ${name}, for good?`,
  says: (organization: string) =>
    `${organization} then says "somebody who left" for them: in the list of people, in invitations, in reports and in the audit log. Their address is gone.`,
  kept: "Where they changed something for others, as an admin or a helper, their name stays until the audit log lets it go.",
  typed: "What somebody typed, such as a reason, is not looked through.",
  apps: (names: string, one: boolean) =>
    `Kept by ${names}: what ${one ? "it calls" : "they call"} them, so that nobody new with the same name comes into their account there.`,
  elsewhere: "the server that they were moved from",
  own: "An app may also keep their name by itself.",
  forGood: "This cannot be taken back.",
  yes: (name: string) => `Yes, take out the name of ${name}`,
  no: "Keep it",
  busy: "Taking out…",
  reading: "what keeps their name",
} as const;

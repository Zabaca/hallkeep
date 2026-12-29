export const words = {
  title: "Their name and address",
  /** The page of somebody whose name is taken out. */
  gone: "Somebody who left",
  taken: (when: string) =>
    `Their name and address were taken out ${when}. Where an app knows them by either, that stays.`,
  for: "For somebody who asks for their data to be gone.",
  from: (day: string) =>
    `Their name and address can be taken out from ${day}, 30 days after they left.`,
  open: (name: string) => `Take out the name of ${name}`,
  ask: (name: string) => `Take out the name and address of ${name}, for good?`,
  says: (organization: string) =>
    `${organization} then says "somebody who left" for them: in the list of people, in invitations, in reports and in the audit log. Their address goes from there. Where an app knows them by it, that stays, and is named here.`,
  kept: "Where they changed something for others themselves, as an admin or a helper, the audit log keeps their name until it lets it go. Where an agent of theirs did it, only their ID stays.",
  typed:
    "Invitations from before they left that they never accepted are not looked for, nor is what somebody typed, such as a reason.",
  waits:
    "A plan, an approval or a move that names them is itself kept up to about 30 days more; what the audit log says of it stays as long as the log does.",
  knows: (app: string, names: string) => `${app} knows them as ${names}.`,
  print: (app: string) =>
    `${app} was told a name of theirs. Hallkeep keeps only a print of it, which cannot be read back.`,
  elsewhere: (name: string) => `The server that they were moved from knew them as ${name}.`,
  stays: "That stays here, or somebody new with such a name would come into their account there.",
  take: (app: string) => `Once their account in ${app} is gone, this takes its ID for them away:`,
  ids: "IDs that say nothing of a person stay as well.",
  own: "An app may also keep their name by itself.",
  forGood: "This cannot be taken back.",
  yes: (name: string) => `Yes, take out the name of ${name}`,
  no: "Keep it",
  busy: "Taking out…",
  reading: "what keeps their name",
} as const;

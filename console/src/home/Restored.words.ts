import { theDate } from "../apps/when.ts";
import { moment } from "../people/moment.ts";

/** What came back, and who can see to it, the API says. */
export const words = {
  title: "Restored from a backup",
  /** `known` is the newest thing that the backup knew of. */
  since: (at: string, known: string | null) => {
    const restored = `Hallkeep was restored from a backup ${moment(at)}.`;
    const lost =
      "What happened after the backup was made is lost, and Hallkeep cannot know what it was.";
    if (known === null) return `${restored} The backup does not say from when it is. ${lost}`;
    return `${restored} The newest thing in the backup is from ${moment(known).replace(/^on /, "")}, and it can have been made later than that. ${lost}`;
  },
  left: "Look at each of these, in this order, with somebody who knows what happened since:",
  /** By the code of each. */
  links: {
    people: "See the people",
    ways_in: "See your own ways in",
    access: "See what each person has",
    rules: "See how people sign in",
    apps: "See the apps",
    saml_certificate: "See the certificate",
    saml_names: "See the apps with SAML",
    outside_logins: "See the outside logins",
    accounts: "See the apps with accounts",
    agents: "See the agents",
    invitations: "Invite them from the people",
    names: "See everybody, also who has left",
  } as Readonly<Record<string, string>>,
  /** For one that is newer than this page. */
  look: "Look at it",
  done: "Yes, all of it was looked at",
  saying: "Saying so…",
  doneMeans:
    "Say so once all of it was looked at. This list is then gone from Home for everybody, and the audit log keeps who said it.",
  byOwner: "An owner says when all of it was looked at.",
  /** Until then, or until the log no longer has the restore. */
  stays: (until: string) =>
    `Until then this stays here, but not after ${theDate(until)}: the audit log does not keep the restore for longer.`,
} as const;

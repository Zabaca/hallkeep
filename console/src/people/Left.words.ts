import { words as shared } from "./shared.words.ts";

/** What could not be read, by the API's word for the part. */
const parts: Record<string, string> = {
  apps_opened: "which apps they signed in to",
  access: "what they could open",
  sign_ins: "which sign-ins ended",
  keys: "which keys stop",
  requests: "what their agents still waited for",
  invitations: "which invitations they sent",
  logins: "which logins rest on what they put there",
  files: "which files name them",
  customers: "whether they keep an app as a customer",
  accounts: "what became of their accounts in apps",
};

/** What could not be read, in one sentence. Files that nobody knows about are told by their names. */
export const unreadOf = (report: {
  unread: readonly string[];
  files_unknown: readonly string[];
}) => {
  const said = report.unread
    .filter((part) => part !== "files" || report.files_unknown.length === 0)
    .map((part) => parts[part] ?? "a part of this");
  if (said.length === 0) return undefined;
  return `Hallkeep could not read ${shared.list(said)} in time, so there may be more.`;
};

export const words = {
  out: (name: string) => `${name} is out`,
  ownStays: "Their sign-in to Hallkeep itself stays theirs.",
  noMore: (organization: string) =>
    `They can no longer sign in with Hallkeep to anything as a member of ${organization}.`,
  ended: (when: string, by: string | undefined) =>
    by === undefined ? `Ended ${when}.` : `Ended ${when} by ${by}.`,
  you: "you",
  onDate: (when: string) => `It was set to end ${when}.`,
  youOut: (organization: string) => `You are out of ${organization}.`,
  operator: "whoever runs Hallkeep",
  /** Where the headline would say what is true of whoever is gone, of someone who is back. */
  back: (since: string | undefined) =>
    `They are here again${since === undefined ? "" : `, since ${since}`}. What follows is about the time before.`,
  closed:
    "What is left to do by hand is in a report that only someone who may read the audit log here can open. Ask an admin for it.",
  only: "Hallkeep could not write this report down. This page has the only copy, as things stood at that moment, and only until you close the tab. Copy it now and keep it.",
  copy: "the report",
  hand: {
    title: "Left to do by hand",
    /** Where Hallkeep does some of it itself. */
    titleAccounts: "Their accounts in apps",
    signed: (when: string) => `They last signed in ${when}.`,
    signedUnread: "Hallkeep could not read whether they signed in to it.",
    remove: "Remove their account there.",
    removeIf: "Remove their account there, if it has one.",
    /** Of whoever belongs here again. */
    ask: "They may use their account there again. Ask them before you remove it.",
    /** Where it could not be read what became of it, or whether they keep it. */
    unsure:
      "Their account there may be open, and it may be one that they keep. Look there, and ask them before you remove it.",
    /** Said once over a list, of everybody alike: nobody is told who else they belong to. */
    same: "If they have one of these apps through another organization too, it is the same account. Ask them before you remove it.",
    /** The same for whoever has the app as a customer and through another organization. */
    stays: "They still have this app. Leave their account there.",
    closed: (when: string | null) =>
      when === null
        ? "Hallkeep closed their account there."
        : `Hallkeep closed their account there ${when}.`,
    beingClosed: "Hallkeep is closing their account there.",
    waitsForPerson: "Their account there waits for somebody's yes.",
    notSure: "Hallkeep could not make sure of their account there. Look there.",
    noneKnown: "Hallkeep knows of no account of theirs there.",
    /** For a word about their account that this page does not know. */
    look: "Look there.",
    inApp: (name: string) => `In the app it is ${name}.`,
    answer: "Answer in the app's page",
    open: (app: string) => `Open ${app}`,
    none: "No sign-in of theirs to an app is known.",
    noneUnread: "Hallkeep could not read whether there is an app left to see to.",
    unused: (n: number, more: boolean, since: string) => {
      const apps = more ? `${n} more` : n === 1 ? "1 app" : `${n} apps`;
      return `${apps} that they could open. No sign-in of theirs is in the log since ${since}.`;
    },
    key: (agent: string, at: number, of: number) =>
      `${of === 1 ? "A key" : `Key ${at} of ${of}`} that they made, of ${agent}, no longer works. Make a new one for what still needs it.`,
    invitation: (address: string) =>
      `The invitation they sent to ${address} does not work until somebody sends it again.`,
    file: (file: string) =>
      `${file} still names them: its next plan is refused as a whole until they are taken out of it.`,
    planned: (file: string, when: string) =>
      `A text of ${file} that was planned ${when} names them and was not applied. Take them out before it is.`,
    unknownFile: (file: string) => `Hallkeep does not know who is named in ${file}. Look in it.`,
    /** What they put into a login that is on: so many certificates, and whether they chose its address. */
    login: (login: string, certificates: number, address: boolean) => {
      const what = [
        ...(certificates === 0
          ? []
          : [certificates === 1 ? "a certificate" : `${certificates} certificates`]),
        ...(address ? ["the address where people sign in"] : []),
      ];
      const key =
        certificates === 0
          ? ""
          : " Whoever has the key to a certificate there can come in as anybody who is connected.";
      return `${login} is on, and rests on ${shared.list(what)} that they put there.${key} Ask whoever runs the other server whether that is still right, and take out what is not.`;
    },
    /** One by OpenID Connect, by what of it was theirs: "by_them", "by_somebody_else" or "not_known". */
    server: (login: string, server: string, setUp: string, client: string) => {
      const who =
        setUp === "by_them"
          ? "They set it up."
          : setUp === "by_somebody_else"
            ? client === "by_them"
              ? "They chose its client."
              : "Hallkeep does not know who chose its client."
            : client === "by_them"
              ? "They chose its client, and Hallkeep does not know who set it up."
              : "Hallkeep does not know who set it up.";
      return `${login} is on, and leads to ${server}. ${who} Whoever runs that server decides who comes in by it: find out whose it is. If it is theirs, or nobody can say, turn the login off on its page, under "Turn it off": another client secret does not keep them out. If it is your organization's, make another client secret there and give it to the login: whoever set the login up or chose its client may know the one it has.`;
    },
    seeLogin: "Open the login",
    see: "Open the invitation",
    /** `unsure`: it can be one that they keep. */
    next: (address: string, unsure: boolean) =>
      `An app that knows people by their address may give whoever has ${address} next the old account. ${unsure ? "Ask them about theirs" : "Close it there"} before that address is invited again.`,
    openToAll: (apps: string) =>
      `Anybody may sign up to ${apps}: they can come in again as somebody new, and an app that knows them by their address gives them their old account.`,
  },
  notice: {
    front: "Its proxy turns away the sign-ins that ended, at the next request.",
    ended: "It does not listen for sign-outs: its own session goes on until it ends it.",
    telling: "Hallkeep is still telling it that they are out.",
    last: (why: string) => `The last try: ${why}`,
    told: (when: string) =>
      `Hallkeep told it ${when} that they are out. If it does not act on that, its own session goes on.`,
    notTold: (why: string | null) =>
      `Hallkeep could not tell it that they are out, and has given up${why === null ? "." : `: ${why}`} Its own session goes on until it ends it.`,
    unknown: "Look there for whether it knows.",
    unread: "Hallkeep could not read whether it was told that they are out.",
    gone: "It is not among the apps here any more.",
    hereUnread: "Hallkeep could not read whether it is still among the apps here.",
  },
  /** On paper, which somebody else can read elsewhere. */
  zone: (zone: string) => `The times here are in the time zone ${zone}.`,
  until: (time: string) =>
    `Until ${time} an app that checks tokens by itself may still accept them.`,
  unseen: "Hallkeep cannot see accounts inside apps.",
  ownPassword:
    "An app with a password of its own may still let them in until their account there is removed.",
  kept: (until: string) => `This report can be opened until ${until}.`,
  what: {
    title: "What ended",
    membership: (organization: string) => `Their membership of ${organization}.`,
    signIns: "Their sign-ins to apps, with what renews them.",
    groups: (groups: string) => `Their place in ${groups}.`,
    apps: (n: number, apps: string) => `Their access to ${n === 1 ? apps : `${n} apps: ${apps}`}.`,
    roles: (roles: string) => `Their role ${roles} in Hallkeep.`,
    keys: (agents: string) => `Keys that they made, of ${agents}.`,
    requests: (n: number, agents: string) =>
      `${n === 1 ? "1 request" : `${n} requests`} of ${agents} that still waited for a yes. Nothing of that was done.`,
  },
  open: "An invitation to them is open.",
  again: "Invite them again",
  print: "Print this report",
  done: {
    label: "Done",
    by: (who: string, when: string) => `Ticked as done by ${who}, ${when}.`,
    somebody: "somebody",
    /** What the box of a line is, for whoever hears it without the line. */
    what: (line: string) => `Done: ${line}`,
    app: (title: string) => `their account in ${title}`,
    key: (agent: string, at: number, of: number) =>
      `a new key for ${agent}${of === 1 ? "" : `, ${at} of ${of}`}`,
    invitation: (address: string) => `the invitation to ${address}`,
    login: (login: string) => `what they put into ${login}`,
    file: (file: string) => `their name in ${file}`,
  },
} as const;

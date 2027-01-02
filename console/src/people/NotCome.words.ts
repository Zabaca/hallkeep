const number = (n: number) => n.toLocaleString("en-GB");
const people = (n: number) => (n === 1 ? "1 person" : `${number(n)} people`);
const letters = (n: number) => (n === 1 ? "1 letter" : `${number(n)} letters`);

export const words = {
  kind: "People",
  title: (n: number) =>
    n === 0 ? "Everybody has come" : `${people(n)} ${n === 1 ? "has" : "have"} not come yet`,
  what: "They were brought from another login, and have not signed in here since. Whoever signs in goes off this list by itself.",
  none: "Whoever was brought from another login has signed in here since, or has left.",
  ends: (when: string) =>
    `The first of the passwords that came with them ends ${when}. After that they need a letter.`,
  needLetter: (n: number) =>
    n === 1
      ? "1 of them gets in by a letter alone."
      : `${number(n)} of them get in by a letter alone.`,
  owners: {
    title: "Owners who have not come",
    detail:
      "Their password does not end, because no other owner counts as able to get in. It ends once another owner has signed in, or has said that their address is theirs. Ask them to.",
  },
  write: {
    title: "Send a letter",
    detail:
      "In it is a link with which they choose how they sign in. It works once, for seven days, and goes to their own address. Sending it says that you know these people.",
    needs: "Who needs one",
    password: (n: number) => `Whose password still works (${number(n)})`,
    works: "Who can sign in with it",
    worksHelp: "A letter helps whoever has forgotten it.",
    marked: (of: number) => `${number(of)} at most can be marked at once.`,
    left: (n: number) =>
      n === 0
        ? "No more letters can go today. Try again tomorrow, or ask whoever runs Hallkeep for more."
        : `${letters(n)} can still go today, invitations and recoveries counted. What goes out here is not there for invitations today.`,
    over: (left: number, marked: number) =>
      `${number(marked)} are marked, so the first ${number(left)} of them get theirs, and nobody can be invited by a letter today. Send the others tomorrow, or ask whoever runs Hallkeep for more a day.`,
    send: (n: number) => (n === 0 ? "Send letters" : `Send ${letters(n)}`),
    none: "Mark none",
    sending: "Sending…",
    noMail: "No letter can be sent: whoever runs Hallkeep has named no mail server.",
  },
  written: {
    sent: (n: number) =>
      n === 0 ? "No letter was sent" : `${letters(n)} ${n === 1 ? "goes" : "go"} out now`,
    not: (n: number) => `${people(n)} got none`,
    unknown: "Somebody who is not here",
    more: "Write to others",
  },
  under: {
    title: "Were written to",
    count: (to: number, not: number) =>
      not === 0
        ? "Each of them has a letter whose link still works."
        : `${number(to)} of them ${to === 1 ? "has" : "have"} a letter whose link still works. ${number(not)} ${not === 1 ? "has" : "have"} none.`,
    detail:
      "Nobody here sees whether a letter came. A letter that the mail server does not take is tried again for a day, so wait that long first. If one did not come by then, open them, stop it there, and send another. If none comes, ask whoever runs Hallkeep: whoever is disabled there gets no letter, and that is not told here.",
    until: (when: string) => `If it came, its link works until ${when}.`,
  },
  roles: {
    title: "Have a role in Hallkeep",
    detail:
      "A link that lasts for days is not for them. Make sure that it is them, open them here and start a recovery: its link lasts an hour.",
  },
  next: (n: number) => (n === 1 ? "Show the last one" : `Show the next ${number(n)}`),
  all: "Who has not come",
  until: (day: string) => `with their password until ${day}`,
  byLetter: "by a letter alone",
  mistake:
    "Somebody was brought by mistake? Open them, and end their membership as anybody else's.",
} as const;

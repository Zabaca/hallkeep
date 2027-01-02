import { onDay } from "../people/moment.ts";

const numbers = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];

export const words = {
  title: "Home",
  /** What the page says before it knows, and to someone who may not read the log. */
  plain: "Today",
  /** The state, in a sentence. `more` when there are others that were not read. */
  today: (n: number, more: boolean) => {
    if (more) return `More than ${n} things happened today`;
    if (n === 0) return "Nothing has happened today";
    return `${numbers[n] ?? n} ${n === 1 ? "thing" : "things"} happened today`;
  },
  /** Said before what happened, since somebody waits for it. */
  waiting: (n: number, more: boolean) => {
    if (more) return `More than ${n} requests wait`;
    return `${numbers[n] ?? n} ${n === 1 ? "request waits" : "requests wait"}`;
  },
  /** Said before what somebody has to do for themselves. */
  toDo: (n: number) => `${numbers[n] ?? n} ${n === 1 ? "thing" : "things"} to do`,
  told: {
    access_asked: "asked for access to {app}",
    access_declined: "said no to {member}, who asked for access to {app}",
  },
  fixes: {
    access_request_not_found:
      "Someone else may have answered it, or it is over. Load the page again to see who waits.",
    own_request: "Ask another admin to answer it.",
  },
  jobs: "What you can do",
  unverified:
    "No app is told your address yet, because nothing has shown that it is yours. Some apps, Grafana among them, let nobody in without one.",
  verify: "Show that it is yours",
  onePasskey:
    "You have one passkey and no other way in. Without the device that holds it, you are locked out.",
  addWay: "Add another way in",
  /** From 30 days before the first of the passwords ends that came from another login. */
  notCome: (n: number, ends: string | null) => {
    const who =
      n === 1
        ? "1 person who was brought from another login has not come yet."
        : `${n.toLocaleString("en-GB")} people who were brought from another login have not come yet.`;
    if (ends === null) return `${who} They get in by a letter alone.`;
    return `${who} The first of their passwords ends ${onDay(ends)}.`;
  },
  /** Of a login by SAML: the other server signs with it, and Hallkeep takes answers by it after that day as well. */
  theirCertificate: (login: string, day: string, over: boolean) =>
    `The certificate of the login “${login}” ${over ? "ended" : "ends"} on ${day}. That server will need a new one, and Hallkeep has to have it before the server uses it. Sign-ins go on after this day.`,
  seeCertificates: "See its certificates",
  writeToThem: "See who, and send them a letter",
  seeNotCome: "See who",
  answerOffer: "Accept or refuse it",
  /** What waits in the apps where Hallkeep looks after the accounts. */
  accounts: {
    stopped: (app: string) => `Hallkeep asks nothing of ${app} any more.`,
    waits: (n: number, app: string) =>
      `${n === 1 ? "1 account" : `${n} accounts`} in ${app} ${n === 1 ? "waits" : "wait"} for an answer.`,
    notDone: (n: number, app: string) =>
      `Hallkeep could not do what was to be done with ${n === 1 ? "1 account" : `${n} accounts`} in ${app}.`,
    open: (app: string) => `Open ${app}`,
    again: (app: string) => `Try again in ${app}`,
    trying: "Trying…",
  },
  happened: "What happened",
} as const;

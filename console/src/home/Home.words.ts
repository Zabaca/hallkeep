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
  happened: "What happened",
} as const;

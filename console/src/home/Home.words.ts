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
  jobs: "What you can do",
  unverified:
    "No app is told your address yet, because nothing has shown that it is yours. Some apps, Grafana among them, let nobody in without one.",
  verify: "Show that it is yours",
  happened: "What happened",
} as const;

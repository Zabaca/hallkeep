export const words = {
  title: "Is it working?",
  untried: (app: string) => `Nobody has signed in to ${app} yet.`,
  added: (app: string) => `${app} is added. Now connect it.`,
  changed: (app: string, when: string) =>
    `${app} was changed ${when}, and nobody has got in since.`,
  works: "It works.",
  got: (who: string, app: string, when: string) => `${who} signed in to ${app} ${when}.`,
  sent: (app: string, when: string) =>
    `Somebody was let in ${when}. Whether ${app} finished the sign-in is not known any more.`,
  waiting: (who: string, app: string) =>
    `${who} was sent on to ${app}, which has not answered yet.`,
  unfinished: (app: string, who: string) =>
    `${app} did not finish the sign-in of ${who}, so they are not in.`,
  stopped: (when: string) => `It stopped working ${when}.`,
  never: (when: string) => `It has not worked yet. The last try was stopped ${when}.`,
  you: "you",
  You: "You",
  somebody: "Somebody",
  why: "Why, and how to mend it",
  off: (app: string) => `${app} is turned off. Nobody can sign in to it.`,
  turnOn: (app: string) => `Turn ${app} on`,
  nowhere: (app: string) =>
    `Nobody can sign in to ${app}: it has no front check and no address to come back to. Add one under Advanced.`,
  turning: "Turning on…",
  today: (at: string) => `today at ${at}`,
  on: (day: string, at: string) => `on ${day} at ${at}`,
  yesterday: (at: string) => `yesterday at ${at}`,
} as const;

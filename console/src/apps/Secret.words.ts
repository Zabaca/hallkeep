const others = (n: number) => (n === 1 ? "another organization" : `${n} other organizations`);

export const words = {
  saved: "Saved, not shown again",
  notShown: "Not shown again",
  lost: "Lost: nobody saved it, and it cannot be shown again",
  renew: "Make a new one",
  /** What is also lost by people whom this page cannot count. */
  others: (n: number) =>
    `People of ${others(n)} use it too, and lose the same. How many is not told here.`,
  reading: (app: string) => `Hallkeep is still reading who can sign in to ${app}.`,
  unread: (app: string) =>
    `Hallkeep could not read who can sign in to ${app}: how many lose it is not known.`,
  secret: {
    label: "Client secret",
    name: "client secret",
    unsure:
      "It is not known whether a new secret was made. If signing in still works, the old one does.",
    title: (app: string) => `Make a new secret for ${app}?`,
    old: "The secret that it has now stops working at once.",
    stops: (app: string) =>
      `Nobody can sign in to ${app} through Hallkeep until you paste the new secret into it.`,
    /** People came from another login server, and the app would know none of them again. */
    fix: "Ask whoever runs the move to keep the ids: they give the command that brought the people once more, and then you come back here.",
    never: "It never was at the other login server",
    neverNote:
      "Then there is nothing to keep. If it was there, each of these people finds nothing of theirs in it, and that stays so.",
    who: (n: number, more: boolean, app: string) =>
      `${more ? "More than " : ""}${n === 1 ? "1 person uses" : `${n} people use`} ${app}.`,
    yes: "Yes, make a new secret",
    busy: "Making it…",
    no: "Keep the one it has",
  },
  key: {
    label: "Proxy key",
    name: "proxy key",
    unsure:
      "It is not known whether a new key was made. If people still get through, the old one works.",
    title: (app: string) => `Make a new proxy key for ${app}?`,
    old: "The key that the proxy has now stops working at once.",
    closed: (app: string) => `Nobody reaches ${app} until the proxy has the new one.`,
    yes: "Yes, make a new key",
    busy: "Making it…",
    no: "Keep the one it has",
  },
} as const;

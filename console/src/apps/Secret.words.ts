const others = (n: number) => (n === 1 ? "another organization" : `${n} other organizations`);

export const words = {
  saved: "Saved, not shown again",
  notShown: "Not shown again",
  lost: "Lost: nobody saved it, and it cannot be shown again",
  renew: "Make a new one",
  /** What is also lost by people whom this page cannot count. */
  others: (n: number) =>
    `People of ${others(n)} use it too, and lose the same. How many is not told here.`,
  secret: {
    label: "Client secret",
    name: "client secret",
    title: (app: string) => `Make a new secret for ${app}?`,
    old: "The secret that it has now stops working at once.",
    stops: (app: string) =>
      `Nobody can sign in to ${app} through Hallkeep until you paste the new secret into it.`,
    who: (n: number, more: boolean, app: string) =>
      `${more ? "More than " : ""}${n === 1 ? "1 person uses" : `${n} people use`} ${app}.`,
    yes: "Yes, make a new secret",
    busy: "Making it…",
    no: "Keep the one it has",
  },
  key: {
    label: "Proxy key",
    name: "proxy key",
    title: (app: string) => `Make a new proxy key for ${app}?`,
    old: "The key that the proxy has now stops working at once.",
    closed: (app: string) => `Nobody reaches ${app} until the proxy has the new one.`,
    yes: "Yes, make a new key",
    busy: "Making it…",
    no: "Keep the one it has",
  },
} as const;

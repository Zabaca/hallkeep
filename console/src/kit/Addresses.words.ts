const list = new Intl.ListFormat("en-GB", { type: "conjunction" });

export const words = {
  part: {
    scheme: "Scheme",
    user: "User name",
    host: "Host",
    port: "Port",
    path: "Path",
    query: "Query",
    fragment: "Fragment",
  },
  none: "none",
  same: "The two addresses are the same, character for character.",
  differ: (parts: string[]) => `They differ only in the ${list.format(parts).toLowerCase()}.`,
} as const;

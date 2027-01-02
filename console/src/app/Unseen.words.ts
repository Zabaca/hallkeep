export const words = {
  link: (address: string | undefined) =>
    `Lost: nobody saw the invitation link for ${address ?? "somebody you invited"}. Make a new one: that ends it.`,
  open: "Open the invitation",
  key: (agent: string | undefined) =>
    `Lost: nobody saw the new key of ${agent ?? "an agent"}. It works until it is ended: end it, and make another.`,
  end: "End that key",
  ending: "Ending it…",
} as const;

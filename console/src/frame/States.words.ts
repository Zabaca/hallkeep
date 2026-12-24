export const words = {
  home: "Go to Home",
  notFound: {
    title: "There is nothing here",
    detail: "The address may be mistyped, or what it named has been removed.",
  },
  notAllowed: {
    title: "You cannot open this",
    detail: (organization: string) => `An admin of ${organization} can give you access.`,
    apps: "Go to my apps",
  },
  offline: {
    title: "You are offline",
    detail: "This needs Hallkeep, which your browser cannot reach right now.",
    retry: "Try again",
  },
} as const;

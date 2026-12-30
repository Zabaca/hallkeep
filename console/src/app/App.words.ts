export const words = {
  console: "the console",
  why: "Why",
  me: "Me",
  /** Of `/apps`, which is a page of the server's: it is also where signing out is. */
  mine: "My apps, and signing out",
  others: "Go to",
  anyone: "your organization",
  barred: (organization: string) => `${organization} asks for more before you can go in`,
  signIn: "Sign in again",
  anotherWay: "Sign in another way",
  outOfDate: "Some of what is on this page could not be read again, so it may be out of date.",
  readAgain: "Read it again",
  inApp: (app: string) => `in ${app}`,
  notYours: {
    title: "This is not an organization of yours",
    detail:
      "Either there is none at this address, or you do not belong to it with the sign-in you have now.",
    to: (organization: string) => `Go to ${organization}`,
  },
} as const;

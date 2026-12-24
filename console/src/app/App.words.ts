export const words = {
  loading: "Loading the console",
  why: "Why",
  me: "Me",
  /** Of `/apps`, which is a page of the server's: it is also where signing out is. */
  mine: "My apps, and signing out",
  others: "Go to",
  anyone: "your organization",
  barred: (organization: string) => `${organization} asks for more before you can go in`,
  signIn: "Sign in again",
} as const;

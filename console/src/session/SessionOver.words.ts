/** Said wherever signing in leaves the page: not all that is on it comes back. */
const copyFirst =
  "not all of it comes back: first copy what you pasted or ticked, and anything that is shown only once.";

export const words = {
  title: "You are no longer signed in",
  detail: (name: string) =>
    `Sign in again as ${name} and you are back here with what you filled in. If somebody else signs in, it is thrown away. Signing in loads this page anew, and ${copyFirst}`,
  signIn: "Sign in",
  going: "Going to sign in…",
  later: "Look at this page first",
  other: {
    title: (name: string) => `${name} is signed in now`,
    detail: (name: string) =>
      `Somebody signed in as ${name} in this browser, so nothing more is sent from this page.`,
    kept: (was: string, is: string) =>
      `What was filled in and not saved is still here. Signing in again as ${was} loads this page anew, and ${copyFirst} All of it is thrown away if you go on as ${is}.`,
    again: (name: string) => `Sign in again as ${name}`,
    go: (name: string) => `Go on as ${name}`,
    someone: "Somebody else",
  },
  unsaid: {
    title: (organization: string) => `${organization} asks for another sign-in`,
    detail:
      "Until then it does not say who is signed in in this browser, so nothing more is sent from this page.",
    kept: `What was filled in and not saved is still here. Signing in loads this page anew, and ${copyFirst} It is all thrown away if somebody else signs in.`,
  },
} as const;

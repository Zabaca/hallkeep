export const words = {
  form: "The sign-in rules",
  ways: "Ways to sign in",
  waysHelp: "Any one of those ticked will do.",
  passkey: "A passkey",
  passkeyNote: "A fingerprint, a face or a key. It counts as the second step too.",
  password: "A password",
  passwordNote: "With a second step beside it, when one is asked for.",
  email_code: "A code by mail",
  emailNote: "Whoever reads their mail gets in.",
  outside_login: "Another login",
  outsideNote: "Set through the API. It is not in use yet.",
  secondGroup: "Second step",
  second: "Ask for a second step",
  secondNote: "After a password or a code by mail.",
  effect: {
    atOnce:
      "It counts at once, also for those who are signed in: whoever does not meet it has to sign in again.",
    removed: (ways: string, n?: number) =>
      `Signing in with ${ways} no longer counts. ${n === undefined ? "Whoever has only that has" : `${n} people have only that and have`} to set up another way when they next sign in.`,
    added: (ways: string) => `People can also sign in with ${ways}.`,
    secondOn: (n?: number) =>
      n === undefined
        ? "Whoever has a password and no second step is asked to set one up when they next sign in."
        : `${n} people have no second step and will be asked to set one up when they next sign in.`,
    secondOff: "A password or a code alone lets people in.",
    noPasskeyOnly:
      "Without passkeys, people who have only a passkey cannot sign in until they set up a password.",
  },
} as const;

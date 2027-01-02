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
  emailNoMail: "There is no mail server here, so no code is sent and nobody gets in by one.",
  /** Of an organization with a mail server of its own, which codes do not go through. */
  emailOwnMail:
    "A code goes through the server of whoever runs Hallkeep, not yours. Where they have none, nobody gets one.",
  outside_login: "Another login",
  outsideNote: "While one is on. See Outside logins.",
  outside_login_of_app: "The app's login at Google or GitHub",
  ofAppNote:
    "Set up by whoever makes the app. Each person connects their own account. It never takes the place of a second step.",
  secondGroup: "Second step",
  second: "Ask for a second step",
  secondNote: "After a password or a code by mail.",
  effect: {
    atOnce:
      "It counts at once, also for those who are signed in: whoever does not meet it has to sign in again.",
    removed: (ways: string) =>
      `Signing in with ${ways} no longer counts. Whoever has only that may not get in any more and would then need a recovery.`,
    added: (ways: string) => `People can also sign in with ${ways}.`,
    /** A code by mail that was ticked, where it is not surely sent. */
    code: {
      nothing: "No code can be sent, so nobody gets in by one.",
      own: "Where whoever runs Hallkeep has a mail server, people can also sign in with a code by mail.",
    },
    secondOn:
      "Whoever has no passkey and no second step may not get in any more and would then need a recovery.",
    secondWithoutMail:
      "There is no mail server, so whoever has a password and no second step cannot set one up: they would need a recovery.",
    mailUnknown:
      "Whether there is a mail server is not known here yet. Without one, whoever has a password and no second step cannot set one up.",
    secondOff: "A password or a code alone lets people in.",
    noPasskeyOnly:
      "Without passkeys, people who have only a passkey cannot sign in until they set up a password.",
  },
} as const;

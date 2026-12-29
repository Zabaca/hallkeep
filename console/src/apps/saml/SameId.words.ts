export const words = {
  others: (n: number) =>
    n === 1
      ? "An app that is here calls itself the same:"
      : `${n} apps that are here call themselves the same:`,
  which: "Which is it?",
  same: "The same account. Whoever has a name in one is the same person in the other.",
  another:
    "Another account there, with people of its own, such as a second workspace. This cannot be taken back.",
  sameNote:
    "Then the app has to say where it takes the answer whenever it sends somebody to sign in. One that does not is refused, since it could be either.",
  say: "Say whether it is the same account.",
} as const;

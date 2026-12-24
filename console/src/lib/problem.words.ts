export const words = {
  several: (n: number) => `${n} things are wrong with this`,
  line: (n: number, what: string) => `Line ${n}: ${what}`,
  unreachable: {
    code: "unreachable",
    title: "Hallkeep did not answer",
    detail: "It may be away, or your connection is.",
    fix: "Check your connection and try again.",
  },
  // The same code, because it is the same thing that happened.
  maybeDone: {
    code: "unreachable",
    title: "Hallkeep did not answer, so this may have been done or not",
    detail: "What is on this page is being read again.",
    fix: "Look whether it was done before you try again.",
  },
  maybeMade: {
    code: "unreachable",
    title: "Hallkeep did not answer, so this may have been added or not",
    detail: "",
    fix: "Try again just as it is. It is not added twice.",
  },
  unexpected: {
    code: "unexpected",
    title: "The console could not finish this",
    detail: "Something here went wrong that it has no words for.",
    fix: "Load the page again. If it happens twice, tell whoever runs Hallkeep.",
  },
} as const;

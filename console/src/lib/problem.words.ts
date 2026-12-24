export const words = {
  several: (n: number) => `${n} things are wrong with this`,
  line: (n: number, what: string) => `Line ${n}: ${what}`,
  unreachable: {
    code: "unreachable",
    title: "Hallkeep did not answer",
    detail: "The request may not have arrived, so nothing should be taken as changed.",
    fix: "Check your connection and try again.",
  },
  unexpected: {
    code: "unexpected",
    title: "The console could not finish this",
    detail: "Something here went wrong that it has no words for.",
    fix: "Load the page again. If it happens twice, tell whoever runs Hallkeep.",
  },
} as const;

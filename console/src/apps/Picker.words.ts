export const words = {
  search: "Find the app",
  which: "Which app is it?",
  list: "Apps that can be added",
  known: "apps that Hallkeep knows",
  any: "Any app with OpenID Connect",
  anyNote: "Also one with no sign-in of its own, and when you are not sure what it has.",
  found: (n: number) => (n === 1 ? "1 app that Hallkeep knows" : `${n} apps that Hallkeep knows`),
  unknown:
    "Hallkeep does not know an app of this name. It can be added all the same, as any app with OpenID Connect.",
  about: (one: {
    tried: boolean;
    version: string | null;
    plan: { single_sign_on: string };
  }): string => {
    const tried =
      one.tried && one.version !== null
        ? `Tried with version ${one.version}`
        : one.tried
          ? "Tried"
          : "From its documentation";
    return one.plan.single_sign_on === "paid" ? `${tried}. Needs a paid plan.` : tried;
  },
  notYet: (why: string) => `Cannot be added yet. ${why}`,
  byCommand: (name: string) =>
    `Not added from here yet. "hallkeep app templates ${name}" says how it is added.`,
} as const;

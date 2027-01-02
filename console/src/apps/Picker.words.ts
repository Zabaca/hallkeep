export const words = {
  search: "Find the app",
  which: "Which app is it?",
  list: "Apps that can be added",
  known: "apps that Hallkeep knows",
  any: "Any app with OpenID Connect",
  anyNote: "Also one with no sign-in of its own, and when you are not sure what it has.",
  anySaml: "Any app with SAML",
  anySamlNote: "For an app that asks for a certificate, an ACS URL or an entity ID.",
  found: (n: number) => (n === 1 ? "1 app that Hallkeep knows" : `${n} apps that Hallkeep knows`),
  coming: "Hallkeep goes on as soon as the list of apps is here.",
  unknown:
    "Hallkeep does not know an app of this name. It can be added all the same, as any app with OpenID Connect or with SAML.",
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
} as const;

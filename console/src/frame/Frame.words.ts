export const words = {
  skip: "Skip to the page",
  home: (organization: string) => `Hallkeep, ${organization}: home`,
  nav: "Main",
  more: "More",
  section: {
    home: "Home",
    apps: "Apps",
    people: "People",
    groups: "Groups",
    agents: "Agents and keys",
    rules: "How people sign in",
    audit: "Audit log",
  },
  offlineBanner: "You are offline. What you see may be out of date, and changes will not be sent.",
} as const;

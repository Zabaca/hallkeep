export const words = {
  apps: "Apps",
  kind: "App",
  off: "It is turned off, so nobody can open it.",
  access: { title: "Who can open it", none: "Nobody can open it yet" },
  as: (role: string) => `as ${role}`,
  settings: {
    title: "Its settings",
    save: "Save",
    busy: "Saving…",
    name: "What people call it",
    token: "What the app is told at sign-in",
    groups: "Groups and roles, also in the ID token",
    groupsNote: "Only for an app that looks for them there",
  },
  needs: {
    title: "What the app asks for",
    issuer: "Issuer",
    client: "Client ID",
    secret: "Client secret",
    shown: "Shown once, when it was made",
  },
  lately: "What happened lately",
} as const;

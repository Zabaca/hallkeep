export const words = {
  can: (app: string, roles: string) =>
    roles === "" ? `Can open ${app}` : `Can open ${app} as ${roles}`,
  cannot: (app: string) => `Cannot open ${app}`,
  form: "Invite somebody",
  address: "Email address",
  opens: (app: string) => `They can open ${app} once they join`,
  opensNot: "Untick it, and they join without it until somebody gives it to them.",
  invite: "Invite",
  busy: "Inviting…",
  sent: (address: string) => `A link to join is on its way to ${address}.`,
  pass: (address: string) =>
    `No letter goes from here: pass this link on to ${address}, and to nobody else. It works once.`,
  link: "the link",
} as const;

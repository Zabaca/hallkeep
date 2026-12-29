export const words = {
  can: (app: string, roles: string) =>
    roles === "" ? `Can open ${app}` : `Can open ${app} as ${roles}`,
  cannot: (app: string) => `Cannot open ${app}`,
  form: "Invite somebody",
  address: "Email address",
  opens: (app: string) => `They can open ${app} once they join`,
  opensNot: "Untick it, and they join without it until somebody gives it to them.",
  invite: "Invite",
  alone: "So far it is only you. Add your colleagues by their email addresses, one at a time.",
  let: (app: string) => `Let them open ${app}`,
  letting: "Letting them…",
  take: (app: string) => `Take ${app} away`,
  taking: "Taking it away…",
  noneHelp: (app: string) => `Until somebody lets them, ${app} turns them away.`,
  letWhat: (app: string) => `From then on they can sign in to ${app}.`,
  takeWhat: (app: string) =>
    `Taking it ends their sign-ins to ${app}, and the server of ${app} cannot give it back to them. Where ${app} does not listen for sign-outs, or uses SAML, whoever is in it now stays in until it ends that itself.`,
  groupToo: "They also have it through a group, which stays.",
  byGroup: (app: string) =>
    `They have ${app} through a group, so it is changed there: take them out of the group.`,
  busy: "Inviting…",
  sent: (address: string) => `A link to join is on its way to ${address}.`,
  pass: (address: string) =>
    `No letter goes from here: pass this link on to ${address}, and to nobody else. It works once.`,
  link: "the link",
} as const;

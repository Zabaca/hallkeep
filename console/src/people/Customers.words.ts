const staysIn = (app: string) =>
  `Where ${app} does not listen for sign-outs, or uses SAML, whoever is in it now stays in until it ends that itself.`;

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
    `Taking it ends their sign-ins to ${app}, and the server of ${app} cannot give it back to them. ${staysIn(app)}`,
  staysIn,
  takeAsk: (app: string) => `Take ${app} away?`,
  roleGoes: (role: string, app: string) => `Their role in ${app}, ${role}, goes with it.`,
  noRoleBack: (app: string) => `Letting them open ${app} again here gives no role.`,
  signedOut: (app: string) =>
    `Their sign-ins to ${app} end, and the server of ${app} cannot give it back to them.`,
  takeYes: (app: string) => `Yes, take ${app} away`,
  takeNo: "Leave it",
  groupToo: (app: string, roles: string[]) => {
    const as =
      roles.length === 0
        ? ""
        : `, with the ${roles.length === 1 ? "role" : "roles"} ${roles.join(", ")}`;
    return `They also have it through a group, which stays${as}. Their sign-ins to ${app} go on.`;
  },
  byGroup: (app: string) =>
    `They have ${app} through a group, so it is changed there: take them out of the group.`,
  busy: "Inviting…",
  sent: (address: string) => `A link to join is on its way to ${address}.`,
  pass: (address: string) =>
    `No letter goes from here: pass this link on to ${address}, and to nobody else. It works once.`,
  link: "the link",
  agent: "The agent",
  waits: "waits for a yes.",
  asksMany: (n: number) => `${n} things wait for a yes.`,
  answer: "Read and answer",
} as const;

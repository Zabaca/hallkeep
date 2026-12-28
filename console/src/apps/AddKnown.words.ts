/** What a template says of an app, as far as the form shows it. */
export interface Fills {
  redirect_addresses: string[];
  public: boolean;
  pkce_required: boolean;
  groups_in_id_token: boolean;
  profile_in_id_token: boolean;
  offline_access: boolean;
}

const also = (fills: Fills) => [
  ...(fills.groups_in_id_token ? ["groups in the ID token"] : []),
  ...(fills.profile_in_id_token ? ["the name and the address in the ID token"] : []),
  ...(fills.offline_access ? ["refresh tokens"] : []),
  ...(fills.pkce_required ? [] : ["no PKCE, which it cannot do"]),
  ...(fills.public ? ["no secret, which it cannot keep"] : []),
];

export const words = {
  title: (app: string) => `Add ${app}`,
  form: (app: string) => `The new ${app}`,
  example: (find: string, example: string) => `${find} Such as ${example}.`,
  submit: (app: string) => `Add ${app}`,
  unknown: "Hallkeep knows no app of this name that it can add.",
  paid: (app: string, plan: string | null) =>
    plan === null
      ? `${app} has single sign-on in paid plans only.`
      : `${app} has single sign-on in paid plans only: ${plan}`,
  /** One line: what is filled in without being asked for. */
  fills: (app: string, paths: string[], fills: Fills) => {
    const way = paths.length === 0 ? [] : [`the way back to ${paths.join(" and ")}`];
    const all = [`the name ${app}`, ...way, ...also(fills)];
    return `Filled in for you: ${all.join(", ")}. Advanced changes it.`;
  },
  name: "What it is called",
  back: "Send people back to",
  backHelp: (patterns: string[]) =>
    `One address on each line. Left empty, it is ${patterns.join(" and ")}.`,
  flags: "Hallkeep also",
  flag: {
    pkce_required: "requires PKCE",
    groups_in_id_token: "names groups and roles in the ID token",
    profile_in_id_token: "puts the name and the address in the ID token",
    offline_access: "gives a refresh token when the app asks",
  },
  address: "its address",
  labels: { title: "What it is called", back: "Send people back to", who: "Who can use it" },
} as const;

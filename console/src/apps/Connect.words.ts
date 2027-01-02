export const words = {
  title: (app: string) => `What ${app} asks for`,
  step: (n: number, app: string) => `${n}. Paste these into ${app}`,
  where: (app: string) =>
    `They go on the single sign-on page in the settings of ${app}. Save there.`,
  client: "Client ID",
  none: "This app has none: it cannot keep a secret.",
  issuer: "Issuer address",
  also: "Also called issuer URL or provider URL.",
  more: "It asks for more addresses",
  discovery: "Discovery address",
  authorization: "Authorization address",
  token: "Token address",
  userinfo: "User info address",
  keys: "Keys address (JWKS)",
  signOut: "Sign-out address",
  scopes: "Scopes",
  all: "What the app asks for",
  moreLabel: "Other addresses",
  public:
    "Does it run in a browser or on a phone, where no secret can be kept? That cannot be changed here: remove this app, at the end of Advanced, and add it with this command.",
  command: "The command",
  noRedirect: (app: string) =>
    `ADDRESS stands for where ${app} takes people back after they signed in. Put that in its place: the settings of ${app} call it the redirect address.`,
  typeRedirect: (address: string) =>
    `ADDRESS stands for ${address}. Not every shell reads it the same: type it there by hand, quoted as yours wants it.`,
} as const;

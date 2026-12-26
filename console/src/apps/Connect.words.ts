export const words = {
  title: (app: string) => `What ${app} asks for`,
  step: (n: number, app: string) => `${n}. Paste these into ${app}`,
  where: (app: string) =>
    `They go on the single sign-on page in the settings of ${app}. Save there.`,
  client: "Client ID",
  secret: "Client secret",
  secretLabel: "client secret",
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
  lost: "Make a new one",
  confirm: {
    title: (app: string) => `Make a new secret for ${app}?`,
    stops: (app: string) =>
      `Nobody can sign in to ${app} through Hallkeep until you paste the new secret into it.`,
    who: (n: number, more: boolean, app: string) =>
      `${more ? "More than " : ""}${n === 1 ? "1 person uses" : `${n} people use`} ${app}.`,
    old: "The secret that it has now stops working at once.",
    yes: "Yes, make a new secret",
    busy: "Making it…",
    no: "Keep the one it has",
  },
} as const;

export const words = {
  what: "what goes into the app",
  where:
    "Look in its settings for single sign-on, SSO or SAML. Many apps ask for one address and find the rest there.",
  list: (app: string) => `What to put into ${app}`,
  metadata: "Metadata address",
  metadataNote: "Also called IdP metadata URL.",
  each: "It asks for them one at a time",
  eachList: (app: string) => `What to put into ${app}, one at a time`,
  id: "Entity ID, or issuer",
  signIn: "Sign-in address, or SSO URL",
  certificate: "Certificate",
  file: "hallkeep-certificate.pem",
} as const;

/** What something is filled from, as the API says it. */
export const sources: Record<string, string> = {
  permanent_id: "a permanent ID",
  address: "their address",
  name: "their name",
  given_name: "their first name",
  family_name: "their last name",
  groups: "their groups",
  roles: "their roles in the app",
};

const parts: Record<string, string> = {
  both: "The answer and what it says of the person",
  answer: "The answer",
  assertion: "What the answer says of the person",
};

export const words = {
  connect: (app: string) => `Put these into ${app}`,
  added: (app: string) =>
    `${app} is added here, so it can be tried now. Give access to whoever tries it first, under “Who can use it”.`,
  now: (app: string) =>
    `If ${app} has not got these yet, put them there first. Then sign in from it once, and only after that confirm or require it for everybody there.`,
  last: (app: string) => `Last, in ${app}`,
  shared: "Another app has the same id",
  own: (app: string) =>
    `If ${app} is another account at the service, with people of its own, say so before anybody opens it. It cannot be taken back.`,
  another: "It is another account",
  saying: "Saying so…",
  said: (app: string) => `${app} counts as another account now, with people of its own.`,
  title: "Connection by SAML",
  label: "How it is connected",
  id: "What the app calls itself (entity ID)",
  address: "Where it takes answers (ACS URL)",
  name: "What it knows people by (name ID)",
  names: (is: string, format: string) => `${sources[is] ?? is}, as ${format}`,
  within: "Names are within",
  meantFor: "Names are meant for",
  attributes: "What else it is told (attributes)",
  told: (name: string, is: string) => `${name}: ${sources[is] ?? is}`,
  nothing: "Nothing",
  signed: "What is signed",
  parts: (signed: string) => parts[signed] ?? signed,
  checks: "Its requests have to be signed",
  anyway: "People get in also where it asks for more than they have",
  yes: "Yes",
  no: "No",
  certificate: "Fingerprint of its certificate (SHA-256)",
} as const;

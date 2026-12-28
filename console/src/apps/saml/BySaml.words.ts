/** What something is filled from, as the API says it. */
const from: Record<string, string> = {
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
  title: "Connection by SAML",
  label: "How it is connected",
  id: "What the app calls itself (entity ID)",
  address: "Where it takes answers (ACS URL)",
  name: "What it knows people by (name ID)",
  names: (is: string, format: string) => `${from[is] ?? is}, as ${format}`,
  within: "Names are within",
  meantFor: "Names are meant for",
  attributes: "What else it is told (attributes)",
  told: (name: string, is: string) => `${name}: ${from[is] ?? is}`,
  nothing: "Nothing",
  signed: "What is signed",
  parts: (signed: string) => parts[signed] ?? signed,
  checks: "Its requests have to be signed",
  anyway: "People get in also where it asks for more than they have",
  yes: "Yes",
  no: "No",
  certificate: "Fingerprint of its certificate (SHA-256)",
} as const;

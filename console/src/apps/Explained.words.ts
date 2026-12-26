import type { components } from "../api/schema.ts";

type Step = components["schemas"]["StepName"];

/** Who the sentence is about: whoever reads it, or somebody else by name. */
export interface About {
  app: string;
  self: boolean;
}

const them = ({ self }: About) => (self ? "you" : "them");

export const words = {
  steps: {
    done: {
      request: (a: About) => `${a.app} sent ${them(a)} to Hallkeep`,
      signed_in: (a: About) => (a.self ? "You are signed in" : "They signed in"),
      app: (a: About) => `${a.app} is turned on`,
      membership: (a: About) => (a.self ? "You belong here" : "They belong here"),
      access: (a: About) => (a.self ? "You may use it" : "They may use it"),
      rules: (a: About) => `How ${a.self ? "you" : "they"} signed in is enough`,
      answered: (a: About) => `Hallkeep sent ${them(a)} back to ${a.app}`,
      fetched: (a: About) => `${a.app} learned who ${a.self ? "you are" : "they are"}`,
      renewed: (a: About) => `${a.app} stayed signed in`,
      signed_out: (a: About) => `${a.app} signed ${them(a)} out`,
    } satisfies Record<Step, (a: About) => string>,
    stopped: {
      request: (a: About) => `What ${a.app} asked for was not right`,
      signed_in: () => "Signing in did not finish",
      app: (a: About) => `${a.app} is turned off`,
      membership: (a: About) => `${a.app} is not open to ${them(a)}`,
      access: (a: About) => (a.self ? "You were not let in" : "They were not let in"),
      rules: (a: About) => `How ${a.self ? "you" : "they"} signed in is not enough`,
      answered: (a: About) => `Hallkeep could not send ${them(a)} back`,
      fetched: (a: About) => `${a.app} did not finish the sign-in`,
      renewed: (a: About) => `${a.app} could not stay signed in`,
      signed_out: () => "Signing out did not finish",
    } satisfies Record<Step, (a: About) => string>,
  },
  mended: (app: string) => `This is mended now. Open ${app} again.`,
  sent: (app: string) => `${app} asked for`,
  may: "It may use",
  mend: "How to mend it",
  allow: "Allow this address",
  question: (app: string) => `Almost there. Is this a page of ${app}?`,
  asked: (app: string) =>
    `To finish signing you in, ${app} asks to have you sent back to an address that Hallkeep did not know yet.`,
  yes: "Yes, allow this address",
  allowing: "Allowing…",
  allowOnly: (app: string) =>
    `Only if that address belongs to ${app}. People are sent there with what signs them in.`,
  give: (name: string, self: boolean) => (self ? "Give yourself access" : `Give ${name} access`),
  giving: "Giving access…",
  turnOn: (app: string) => `Turn ${app} on`,
  turning: "Turning on…",
  underAdvanced: "You can add it on the app's page, under Advanced.",
} as const;

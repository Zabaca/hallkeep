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
  mended: "This is mended now.",
  again: (app: string) => `This is mended now. Open ${app} again.`,
  more: "This is mended now. One more thing stands in the way.",
  sent: (app: string) => `${app} asked for`,
  may: "It may use",
  mend: "How to mend it",
  allow: "Allow this address",
  asked: "Asked for",
  /** An address that came by way of a browser: a link on any page can send it, so the app may not
   * have. By the API's code. */
  inName: {
    redirect_address: (app: string) =>
      `Somebody asked in ${app}'s name for people to be sent back to an address that it does not have here. A link on any page can ask that.`,
    sign_out_address: (app: string) =>
      `Somebody asked in ${app}'s name for people to be sent back, after signing out, to an address that it does not have here. A link on any page can ask that.`,
  } as Record<string, ((app: string) => string) | undefined>,
  leave: "If you did not just try to sign in, leave this as it is. Nothing is broken by it.",
  there: ", under Advanced",
  byIt: ", with the command below",
  below: "The new secret is shown on this page, to be copied.",
  question: (app: string) => `${app} wants people sent back to`,
  usual: "That is usual: an app has a page of its own for it.",
  yes: "Allow it",
  partly: (app: string) =>
    `There is no button for this one: Hallkeep does not write down every part of an address, since a secret could stand in it, and shows "..." for the rest. Copy the whole address from the settings of ${app} and type it in.`,
  type: "Type the address in",
  youStopped: "You did not get in.",
  youWouldStop: "You cannot get in.",
  /** Why, to the reader about themselves, by the API's code. */
  yours: {
    no_access: (app: string) => `Neither you nor a group of yours was given access to ${app}.`,
    person_disabled: () => "You are disabled in this whole Hallkeep.",
    membership_ended: () => "Your membership here has ended.",
    sign_in_missing: () => "You signed in longer ago than this organization takes.",
    another_way_missing: () => "You have to sign in another way here.",
    sign_in_method_missing: () =>
      "This organization asks for another way to sign in than you used.",
    second_step_missing: () =>
      "This organization asks for a second step after the password, and you have not done one.",
  } as Record<string, ((app: string) => string) | undefined>,
  allowing: "Allowing…",
  allowOnly: (app: string) =>
    `Only if that address belongs to ${app}. People are sent there with what signs them in.`,
  give: (name: string, self: boolean) => (self ? "Give yourself access" : `Give ${name} access`),
  giving: "Giving access…",
  turnOn: (app: string) => `Turn ${app} on`,
  turning: "Turning on…",
  mayMiss: (app: string) =>
    `${app} has not asked Hallkeep for the name or the address yet. Only if it says that it has none: turn on "Name and address, also in the ID token" under Advanced and sign in again.`,
  underAdvanced: "You can add it on the app's page, under Advanced.",
  inEither: (app: string) =>
    `Change it in ${app} itself, or here on its page, under Advanced, where you see first what that does.`,
} as const;

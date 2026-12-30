import { words as time } from "../../lib/time.words.ts";

const count = new Intl.NumberFormat(time.locale);
const people = (n: number) => (n === 1 ? "1 person" : `${count.format(n)} people`);

/** What Hallkeep finds by itself, how it does what it does in this app, and ending that. */
export const words = {
  night: {
    title: "What Hallkeep found by itself",
    fits: (at: string, someAsk: boolean) =>
      someAsk
        ? `Hallkeep looked ${at}, and nothing differed but what waits for somebody's word.`
        : `Hallkeep looked ${at}, and each account was as it should be.`,
    differs: (at: string, n: number) =>
      `Hallkeep looked ${at}, and ${n === 1 ? "1 account was" : `${count.format(n)} accounts were`} not as ${n === 1 ? "it" : "they"} should be. This would put it right:`,
    onlyShown: "Nothing was done about it. See what differs now, and you can say yes to it.",
    putRight:
      "What needs nobody's word is put right by itself, as you have it set. For the rest, see what differs now.",
  },

  form: (app: string) => `What Hallkeep does in ${app}`,
  submit: "Save",
  busy: "Saving…",
  takesBack:
    "With this change the accounts have to be read again, and each yes that is not done yet is asked for anew.",
  labels: {
    closing: "When somebody should no longer have an account",
    puts_right: "Put right each night what differs",
    "ways.external_ids": "Our id for a person",
    "ways.finds_by_address": "How it finds an account by an address",
    "ways.changes": "How an account in it is changed",
    "ways.keeps_user_name": "It keeps the user name that it is sent",
    "ways.finds_by_external_id": "It finds an account by our id",
    "ways.closed_holds_address": "An account that is turned off keeps its address",
    "ways.plain_json": "It takes only plain JSON",
  },
  closing: { deactivate: "Turn it off", delete: "Delete it for good" },
  deletes: (aDay: number, own: string) =>
    `Whatever is in it goes with it, and nothing brings it back. Up to ${count.format(aDay)} are deleted in a day without another word, but none before somebody has said that nobody outside ${own} uses the workspace.`,
  putsRight:
    "Hallkeep compares the accounts once a day, and without this it only shows what differs. With it, accounts are made, changed and closed without another yes. Whatever needs somebody's word goes on waiting for it.",
  how: (app: string) => `How ${app} differs from most apps`,
  howHelp: (app: string) =>
    `What ${app} says of SCIM in its help tells you. As long as nothing is wrong, leave these as they are.`,
  external_ids: {
    kept: "It keeps the id, and takes another one later",
    kept_as_made: "It keeps only the one that an account was made with",
    not_kept: "It does not keep it",
  },
  finds_by_address: {
    standard: "As the standard has it, by emails.value",
    email: "By email",
    never: "Not at all: the whole list is read",
  },
  changes: {
    patch: "One field at a time, with PATCH",
    patch_together: "All fields together, with PATCH",
    put: "The whole account, with PUT",
  },
  keeps_user_name: "Not for one that makes a user name of its own out of it.",
  finds_by_external_id: "Without this the whole list is read.",
  closed_holds_address:
    "Not for one where somebody else can have the address by then. There, one that is turned off is somebody's only by its id.",
  plain_json: "application/json, where the standard has application/scim+json.",

  stop: {
    trigger: "Stop looking after the accounts",
    title: (app: string) => `Stop looking after the accounts in ${app}?`,
    stay: (app: string, n: number) =>
      `The accounts of ${people(n)} stay in ${app} as they are. Nothing here closes them after that, also when their person leaves.`,
    known: "All that is known of the accounts, with each yes and each answer that somebody gave.",
    token: (app: string) => `The token. To begin again, ${app} has to give you one.`,
    note: (app: string) =>
      `To have accounts closed first, take ${app} from their people, and wait until that is done.`,
    yes: "Yes, stop",
    busy: "Stopping…",
    no: "Go on looking after them",
    gone: (app: string) =>
      `Hallkeep looks after the accounts in ${app} no more. Each stays there as it was. Close in ${app} whatever should not be open.`,
  },
} as const;

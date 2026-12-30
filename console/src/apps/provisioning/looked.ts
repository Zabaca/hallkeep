import type { Answer } from "../../api/client.ts";
import { words } from "./Accounts.words.ts";

export type Provisioning = Answer<"get", "/apps/{app}/provisioning">;
export type Look = Answer<"get", "/apps/{app}/provisioning/preview">;
export type Preview = NonNullable<Look["last"]>;
export type Line = Answer<
  "get",
  "/apps/{app}/provisioning/preview/{preview}/lines"
>["items"][number];
export type Kind = keyof Preview["counts"];

/** What waits for somebody first, then what is done, then what is only to be known. */
const ORDER: Record<Kind, number> = {
  asks: 0,
  make: 1,
  match: 2,
  change: 3,
  turn_off: 4,
  delete: 5,
  delete_at_once: 6,
  of_nobody: 7,
  not_told: 8,
  address_taken: 9,
  stays: 10,
  of_others: 11,
  fits: 12,
};

/** Those of which there are some, in their order. */
export const kindsIn = (counts: Preview["counts"]): Kind[] =>
  (Object.keys(ORDER) as Kind[])
    .filter((kind) => counts[kind] > 0)
    .sort((a, b) => ORDER[a] - ORDER[b]);

/** So few that each stands there by name from the start. */
const FEW = 10;
export const areFew = (counts: Preview["counts"]): boolean =>
  Object.values(counts).reduce((all, one) => all + one, 0) <= FEW;

/** What a yes to the whole covers, as the API has it: never what is asked about one by one, nor what is deleted. */
const COVERED = ["make", "match", "change", "turn_off"] as const;

/** Whether some yes is asked for on such a line: the one to the whole, that to the deletions, or one by one. */
export const takesYes = (kind: Kind): boolean =>
  kind === "asks" || kind === "delete" || COVERED.some((one) => one === kind);

/**
 * What the button says. The first yes is one to looking after them at all, so there is something to say yes to also
 * where nothing would be done now.
 */
export const yesTo = (
  counts: Preview["counts"],
  app: string,
  isFirst: boolean,
): string | undefined => {
  const does = COVERED.filter((kind) => counts[kind] > 0);
  const all = does.reduce((sum, kind) => sum + counts[kind], 0);
  if (all === 0) return isFirst ? words.yes.first(app) : undefined;
  if (isFirst && areFew(counts)) return words.yes.few(all);
  return words.yes.does(does.map((kind) => words.yes[kind](counts[kind])));
};

/**
 * Whether the last look is shown as a question. One that Hallkeep took by itself at night is none, once the accounts are
 * looked after: nobody asked for it.
 */
export const isAsked = (last: Preview, state: Provisioning["state"]): boolean =>
  last.agreed_at === null && (last.asked_for || state === "setting_up");

/**
 * What is changed in the app and not said yet above it: a new account with their name and address needs no list of them,
 * and our own id for them says nothing to anybody who reads this.
 */
export const changesShown = ({
  person,
  address,
  step,
}: Pick<Line, "person" | "address" | "step">) =>
  (step?.changes ?? []).filter(
    ({ field, from, to }) =>
      field !== "external_id" && !(from === null && (to === person?.name || to === address)),
  );

/** What the look of a night shows: what would be done, and not what waits above or is only to be known. */
const DIFFER: readonly Kind[] = ["make", "match", "change", "turn_off", "delete", "delete_at_once"];
export const differing = (counts: Preview["counts"]): Kind[] =>
  kindsIn(counts).filter((kind) => DIFFER.includes(kind));

/** What of a connection is set beside its address and token, by the names of the API. */
export const settingsOf = ({ connection }: Pick<Provisioning, "connection">) => ({
  closing: connection?.closing ?? "deactivate",
  puts_right: connection?.puts_right ?? false,
  "ways.external_ids": connection?.ways.external_ids ?? "kept",
  "ways.finds_by_external_id": connection?.ways.finds_by_external_id ?? true,
  "ways.finds_by_address": connection?.ways.finds_by_address ?? "standard",
  "ways.changes": connection?.ways.changes ?? "patch",
  "ways.keeps_user_name": connection?.ways.keeps_user_name ?? true,
  "ways.closed_holds_address": connection?.ways.closed_holds_address ?? true,
  "ways.plain_json": connection?.ways.plain_json ?? false,
});
type Settings = ReturnType<typeof settingsOf>;

const namesOf = (settings: Settings) => Object.keys(settings) as (keyof Settings)[];

/** How many are not as most apps have it, which is what a new connection has. */
export const unusualIn = (settings: Settings): number => {
  const usual = settingsOf({ connection: null });
  return namesOf(settings).filter((name) => settings[name] !== usual[name]).length;
};

/** Whether a change makes what was read and agreed to void. What nights do was shown to nobody. */
export const takesYesesBack = (is: Settings, becomes: Settings): boolean =>
  namesOf(is).some((name) => name !== "puts_right" && is[name] !== becomes[name]);

export type Waiting = Answer<"get", "/apps/{app}/provisioning/waiting">["items"][number];

/** As many as one yes takes at most, so that those alike are there with the first. */
export const WAITING_PAGE = 100;

/** Nobody can say yes to these: the app did not do what it was asked, and says why. */
export const isUndone = ({ answer, step }: Pick<Waiting, "answer" | "step">): boolean =>
  answer === null && step?.trouble != null;

/** The app was to make an account for them and did not. */
export const hasNone = (one: Pick<Waiting, "answer" | "step">): boolean =>
  isUndone(one) && one.step?.account == null;

/** How many there are of each reason, the most frequent first. */
export const troublesIn = (
  all: readonly Pick<Waiting, "answer" | "step">[],
): [string, number][] => {
  const counted = new Map<string, number>();
  for (const one of all.filter(isUndone)) {
    const trouble = one.step?.trouble ?? "";
    counted.set(trouble, (counted.get(trouble) ?? 0) + 1);
  }
  return [...counted].sort(([, a], [, b]) => b - a);
};

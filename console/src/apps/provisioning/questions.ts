import type { Problem } from "../../lib/problem.ts";
import { type Line, type Preview, WAITING_PAGE, type Waiting } from "./looked.ts";
import { words } from "./Questions.words.ts";

type Asked = Exclude<keyof typeof words.ask, "none">;

/** Which question it is: what a yes means, and whose the account was. Undefined where nobody can say yes here. */
export const askedOf = ({ answer, had_by, step }: Pick<Waiting, "answer" | "had_by" | "step">) => {
  // The last is what somebody says, and no question.
  if (answer === null || answer === "not_theirs") return undefined;
  if (answer === "take_over") return had_by === null ? "from_elsewhere" : "of_before";
  // With nobody named, it is asked as what it is all the same.
  if (answer === "hand_over" && had_by === null) return "theirs";
  // Only this reason says that somebody was known by it. Else it fits both, which is so in each case.
  if (answer === "hand_over" && step?.why?.code !== "somebody_elses") return "of_both";
  return answer satisfies Asked;
};

/** They have yet to show that their address is theirs. It is no question to anybody, and the API does not count it. */
export const isNotTold = ({ step }: Pick<Waiting, "step">): boolean =>
  step?.why?.code === "not_told";

export const questionOf = (one: Waiting, app: string): string =>
  words.ask[askedOf(one) ?? "none"](one.person.name, app, one.had_by?.name ?? "");

export const yesOf = (one: Waiting): string | undefined => {
  const asked = askedOf(one);
  return asked && words.yes[asked](one.person.name, one.had_by?.name ?? "");
};

/** Where it stands in a list by now: another question about the same person is another one. */
export const placeOf = (one: Waiting, all: readonly Waiting[]): number =>
  all.findIndex((other) => other.person.id === one.person.id && other.read === one.read);

/**
 * Those that can be said yes to beside this one, in a list. Never what closes or deletes an account, and none that names
 * somebody else. The reason has to be the same as well, or whoever reads the first would not know what the others are.
 * Those of which somebody had said that they are not theirs come first.
 */
export const alikeTo = (one: Waiting, all: readonly Waiting[]): Waiting[] => {
  const asked = askedOf(one);
  if (one.alone || !one.may_answer) return [];
  if (one.answer !== "theirs" && (one.answer !== "take_over" || one.had_by !== null)) return [];
  const isAlike = (other: Waiting) =>
    other.person.id !== one.person.id &&
    other.answer === one.answer &&
    askedOf(other) === asked &&
    !other.alone &&
    other.may_answer &&
    other.step?.why?.code === one.step?.why?.code;
  const alike = all.filter(isAlike).slice(0, WAITING_PAGE);
  return [
    ...alike.filter((other) => other.said_not_theirs),
    ...alike.filter((other) => !other.said_not_theirs),
  ];
};

export const yesToAll = (one: Waiting, many: number): string => {
  const asked = askedOf(one);
  if (many === 0 || (asked !== "theirs" && asked !== "from_elsewhere")) return words.yesToNone;
  return words.yesToAll[asked](many);
};

const isSame = (one: string, other: string | null | undefined): boolean =>
  one.toLowerCase() === other?.toLowerCase();

/**
 * What is wrong with one address in an account, or undefined where nothing is. The API says it of accounts that fit one
 * person. Where one goes from somebody or something else to them, it says nothing of any, also not which are theirs from
 * before. So of each other than the one that they have here, that is all that is said. `had` is whoever had it.
 */
export const strangeIn = (
  one: Waiting,
  address: string,
  had?: { name: string; address: string },
): string | undefined => {
  const strange = one.step?.strange.find((other) => other.address === address);
  if (strange === undefined) {
    const changesHands = one.answer === "hand_over" || one.answer === "take_over";
    if (!changesHands || isSame(address, one.address)) return undefined;
    const whose = had && isSame(address, had.address) ? [words.ofOthers([had.name])] : [];
    return [words.notHere(one.person.name), ...whose].join(", ");
  }
  return [
    words.notTheirs(one.person.name),
    ...(strange.of.length > 0 ? [words.ofOthers(strange.of.map((who) => who.name))] : []),
    ...(strange.invited ? [words.invited] : []),
  ].join(", ");
};

/** All addresses of the account, with those that only the question names. */
export const addressesIn = ({ step }: Waiting): string[] => [
  ...new Set([
    ...(step?.account?.addresses ?? []),
    ...(step?.strange ?? []).map((one) => one.address),
  ]),
];

/** Whether the account has the address that this person has here: then no other can be made for them. */
export const hasTheirAddress = (one: Waiting): boolean => {
  const theirs = one.address?.toLowerCase();
  const there = [...addressesIn(one), one.step?.account?.user_name ?? ""];
  return theirs !== undefined && there.some((address) => address.toLowerCase() === theirs);
};

/** Something can be answered here, and only by a higher role. The API takes a "no" wherever one account is named. */
export const isAboveTheirRole = (one: Waiting): boolean =>
  !one.may_answer &&
  !one.may_say_not_theirs &&
  (askedOf(one) !== undefined || one.step?.account != null);

/** An account in one line, for a row of a table. */
export const rowOf = (one: Waiting, app: string): string => {
  const account = one.step?.account;
  const says = [
    ...(account == null ? [] : [account.name ?? account.user_name]),
    ...addressesIn(one).map((address) => {
      const strange = strangeIn(one, address);
      return strange === undefined ? address : `${address} (${strange})`;
    }),
  ];
  const row = words.row(app, says.join(", "));
  return one.said_not_theirs ? words.saidNotTheirsToo(row) : row;
};

/** So many are named in the dialog. */
const NAMED = 10;

const nameOf = ({ person, address, step, said_not_theirs }: Line): string => {
  const { whose, nobody } = words.deletions;
  const account = step?.account;
  const name =
    person === null
      ? whose(account?.name ?? nobody, account?.user_name ?? null)
      : whose(person.name, address);
  return said_not_theirs ? words.saidNotTheirsToo(name) : name;
};

/**
 * What the dialog that deletes says goes: the first by name, how many more, and of how many of those somebody had said that
 * they are not theirs. Those numbers are the API's, since not all lines are read here.
 */
export const deletedBy = (
  last: Pick<Preview, "counts" | "said_not_theirs">,
  lines: readonly Line[],
): string[] => {
  const named = lines.slice(0, NAMED);
  const more = last.counts.delete - named.length;
  const denied = last.said_not_theirs.delete - named.filter((one) => one.said_not_theirs).length;
  const { more: says, deniedMore } = words.deletions;
  return [
    ...named.map(nameOf),
    ...(named.length > 0 && more > 0 ? [says(more)] : []),
    ...(named.length > 0 && denied > 0 ? [deniedMore(denied)] : []),
  ];
};

/** The API names people by their ids where it says for whom something stays as it is. */
export const byName = (problem: Problem, people: readonly Waiting[]): Problem => ({
  ...problem,
  detail: people.reduce(
    (detail, { person }) => detail.replaceAll(person.id, person.name),
    problem.detail,
  ),
});

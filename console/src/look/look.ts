import type { Answer } from "../api/client.ts";
import { words } from "./Look.words.ts";

export type Look = Answer<"get", "/look">;
type Parts = Look["set"];

/** The parts that the form saves, by their names in the API. A picture is sent by itself. */
export const fieldsOf = ({ set }: Look) => ({
  colour: set.colour ?? "",
  line: set.line ?? "",
  help_address: set.help_address ?? "",
  terms_address: set.terms_address ?? "",
  privacy_address: set.privacy_address ?? "",
});

/** As the API takes them: an empty one is set no more. */
export const sent = (changes: Partial<ReturnType<typeof fieldsOf>>) =>
  Object.fromEntries(
    Object.entries(changes).map(([name, value]) => [name, value === "" ? null : value]),
  );

/** What is set, in a line of a list. */
export const summary = ({ set }: { set: Parts }, nothing: string = words.nothing): string => {
  const parts = [
    (set.picture !== null || set.picture_dark !== null) && words.parts.picture,
    set.colour !== null && words.parts.colour,
    set.line !== null && words.parts.line,
    (set.help_address ?? set.terms_address ?? set.privacy_address) !== null && words.parts.links,
  ].filter((part) => part !== false);
  return parts.length === 0 ? nothing : words.with(parts);
};

/** How many of the parts under "Advanced" are set. */
export const advancedSet = ({ set }: Look): number =>
  [set.picture_dark, set.line, set.help_address, set.terms_address, set.privacy_address].filter(
    (part) => part !== null,
  ).length;

/** The same of what the pages show, in the middle of a sentence. */
export const shownAs = ({ shown }: { shown: Parts }): string => {
  const said = summary({ set: shown });
  return said.charAt(0).toLowerCase() + said.slice(1);
};

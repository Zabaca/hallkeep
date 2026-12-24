import { Icon } from "./Icon.tsx";
import { words } from "./Name.words.ts";
import "./Name.css";

export type Kind = "person" | "agent" | "group" | "app" | "file";

export interface Named {
  kind: Kind;
  name: string;
}

/**
 * A thing's mark and its name, never one without the other. With `onOpen` the name is a
 * handle: pressing it opens the thing beside what mentioned it.
 */
export const Name = ({
  kind,
  name,
  thing,
  onOpen,
  expanded,
}: Named & {
  /** What it opens, as `Beside` knows it: closing that comes back to this name. */
  thing?: string | undefined;
  onOpen?: (() => void) | undefined;
  expanded?: boolean | undefined;
}) => {
  const inside = (
    <>
      <Icon name={kind} />
      <span className="visually-hidden">{words.kind[kind]} </span>
      {name}
    </>
  );
  return onOpen === undefined ? (
    <span className="name">{inside}</span>
  ) : (
    <button
      type="button"
      className="name handle"
      data-thing={thing}
      onClick={onOpen}
      aria-expanded={expanded}
    >
      {inside}
    </button>
  );
};

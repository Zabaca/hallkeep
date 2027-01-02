import { useEffect, useRef } from "react";
import { type ReadList, useList } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Log } from "../kit/Log.tsx";
import { moveFocus } from "../lib/focus.ts";
import type { Load } from "../lib/load.ts";
import { words } from "./Happened.words.ts";
import { type AuditEntry, Sentence } from "./Sentence.tsx";

/** Gets the next of a list, at its end. With the last of it the button goes, and the keyboard to what came. */
export const More = ({ of, label = words.more }: { of: ReadList<unknown>; label?: string }) => {
  /** The list above the button that was pressed, and how many lines it had. */
  const from = useRef<{ list: Element; lines: number }>(undefined);
  const { more } = of;
  const isAll = more === undefined;
  useEffect(() => {
    if (!isAll || from.current === undefined) return;
    const { list, lines } = from.current;
    from.current = undefined;
    const next = list.querySelectorAll("li")[lines];
    if (next === undefined || document.activeElement !== document.body) return;
    next.tabIndex = -1;
    moveFocus(next, { preventScroll: true });
  }, [isAll]);
  if (more === undefined) return null;
  const get = () => {
    const list = document.activeElement?.closest(".action")?.previousElementSibling;
    if (list) from.current = { list, lines: list.querySelectorAll("li").length };
    return more();
  };
  return <ActionButton label={label} busyLabel={words.getting} action={get} />;
};

const lines = (load: Load<AuditEntry[]>) =>
  load.state !== "ready"
    ? load
    : {
        ...load,
        value: load.value.map((entry) => ({
          id: entry.id,
          at: entry.at,
          sentence: <Sentence entry={entry} />,
        })),
      };

/** A part of the audit log, the newest first, with a way to what came before. */
export const Happened = ({
  of,
  none = words.none,
}: {
  of: ReadList<AuditEntry>;
  /** What it says when there is nothing. */
  none?: string;
}) => (
  <>
    <Log of={lines(of.load)} compact empty={{ title: none }} />
    <More of={of} />
  </>
);

/** What happened to one thing lately, or was done by it. */
export const HappenedTo = ({ id }: { id: string }) => (
  <Happened of={useList("/audit-log", {}, { about: [id] }, 10)} />
);

import { type ReadList, useList } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Log } from "../kit/Log.tsx";
import type { Load } from "../lib/load.ts";
import { words } from "./Happened.words.ts";
import { type AuditEntry, Sentence } from "./Sentence.tsx";

/** Gets the next of a list, at its end. */
export const More = ({ of, label = words.more }: { of: ReadList<unknown>; label?: string }) =>
  of.more === undefined ? null : (
    <ActionButton label={label} busyLabel={words.getting} action={of.more} />
  );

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

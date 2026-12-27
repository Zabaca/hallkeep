import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { useOpen } from "../frame/use-open.ts";
import { Log } from "../kit/Log.tsx";
import type { Load } from "../lib/load.ts";
import { More } from "../log/Happened.tsx";
import { type AuditEntry, Sentence } from "../log/Sentence.tsx";
import { words } from "./App.words.ts";

/** Of what stopped somebody, or the app: these have an explanation behind their reference. */
const STOPPED = ["app_refused", "app_request_refused", "refresh_replayed"];

/** What happened to the app lately, and why where somebody was stopped. */
export const Lately = ({ app }: { app: string }) => {
  const log = useList("/audit-log", {}, { about: [app] }, 10);
  const { show } = useOpen();
  const { caller } = useOrganization();
  const lines = (load: Load<AuditEntry[]>) =>
    load.state !== "ready"
      ? load
      : {
          ...load,
          value: load.value.map((entry) => {
            const { reference } = entry;
            const why = () => show(`why.${reference}`);
            return {
              id: entry.id,
              at: entry.at,
              // Short here: all that was sent is one press away, behind "Why?".
              sentence:
                entry.kind === "app_request_refused" ? (
                  words.wrong(entry.actor.id === caller.id, entry.actor.name)
                ) : (
                  <Sentence entry={entry} />
                ),
              undo:
                reference !== null && STOPPED.includes(entry.kind)
                  ? { label: words.why, busyLabel: words.why, action: why }
                  : undefined,
            };
          }),
        };
  return (
    <>
      <Log of={lines(log.load)} compact empty={{ title: words.nothing }} />
      <More of={log} />
    </>
  );
};

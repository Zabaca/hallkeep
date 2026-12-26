import { useEffect, useState } from "react";
import type { Path } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { readAgain } from "../api/read.ts";
import { type Problem, toProblem } from "../lib/problem.ts";
import { words as text } from "./Effect.words.ts";
import { type Touches, worse } from "./touches.ts";
import { words } from "./words.ts";

/** How long after a tick or a letter it is asked. */
const PAUSE = 400;
const PATH = "/rules/touches" as Path<"post">;
/** What Save would be refused with too, which is worth saying before it is pressed. */
const refusal = /^(rules_|value_)/;

/** The last answer, and the change that it is about. Neither of the two: nobody could count. */
interface Said {
  key: string;
  touches?: Touches;
  problem?: Problem;
}

/** Asks about the change after a short pause, and keeps the last answer until the next is there. */
const useTouches = (key: string | undefined, version: string | undefined): Said | undefined => {
  const api = useApi();
  const [said, setSaid] = useState<Said>();
  useEffect(() => {
    if (key === undefined) {
      setSaid(undefined);
      return;
    }
    const stop = new AbortController();
    const timer = setTimeout(() => {
      const asked = api.post(PATH, {} as never, JSON.parse(key) as never, {
        version,
        signal: stop.signal,
      });
      asked.then(
        (got) => {
          if (!stop.signal.aborted) setSaid({ key, touches: got.value as unknown as Touches });
        },
        (thrown) => {
          if (stop.signal.aborted) return;
          const problem = toProblem(thrown);
          // Somebody else changed the rules: they are read again, and then asked about again.
          if (problem.code === "version_old") void readAgain();
          else setSaid({ key, ...(refusal.test(problem.code) ? { problem } : {}) });
        },
      );
    }, PAUSE);
    return () => {
      clearTimeout(timer);
      stop.abort();
    };
  }, [api, key, version]);
  return said;
};

/** What a change of the rules does to people, before it is saved. */
export const Effect = <C extends object>({
  change,
  version,
  refused,
  sentences,
}: {
  /** What Save would send, or nothing when it would change nothing. */
  change: C | undefined;
  version: string | undefined;
  /** The change that Save was just refused for: that stands at its field. */
  refused: string | undefined;
  /** Of a change: what it makes stricter, for when nobody counted, and what it loosens. */
  sentences: (change: C) => { stricter: string[]; looser: string[] };
}) => {
  const key = change === undefined ? undefined : JSON.stringify(change);
  const said = useTouches(key, version);
  if (key === undefined) return null;
  if (said?.problem !== undefined && said.key === refused) return null;

  const lines = (): string[] => {
    if (said === undefined) return [text.counting];
    if (said.problem !== undefined) {
      const { detail, fix } = said.problem;
      return fix === undefined ? [detail] : [detail, fix];
    }
    const { stricter, looser } = sentences(JSON.parse(said.key) as C);
    if (said.touches === undefined) {
      return [...stricter, ...looser, ...(stricter.length > 0 ? [text.notCounted] : [])];
    }
    const counted = worse(said.touches).map(([what, people]) => text[what](people));
    const nobody = counted.length === 0 && (stricter.length > 0 || looser.length === 0);
    return [...counted, ...(nobody ? [text.nothing] : []), ...looser];
  };
  return (
    <div className="effect" role="status">
      <h3>{words.does}</h3>
      {lines().map((line) => (
        <p key={line}>{line}</p>
      ))}
    </div>
  );
};

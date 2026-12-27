import { useEffect, useRef, useState } from "react";
import type { Body } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { readAgain } from "../api/read.ts";
import { type Problem, toProblem } from "../lib/problem.ts";
import { words as text } from "./Effect.words.ts";
import { type Touches, worse } from "./touches.ts";
import { words } from "./words.ts";

/** How long after a tick or a letter it is asked. */
const PAUSE = 400;
/** What Save would be refused with too, which is worth saying before it is pressed. */
const refusal = /^(rules_|value_)/;

/** The last answer, and the change that it is about. Neither of the two: nobody could count. */
interface Said {
  key: string;
  touches?: Touches;
  problem?: Problem;
}

/**
 * Asks about the change after a short pause, one question at a time, and keeps the last answer until
 * the next is there.
 */
const useTouches = (key: string | undefined, version: string | undefined): Said | undefined => {
  const api = useApi();
  const [said, setSaid] = useState<Said>();
  const before = useRef<Promise<void>>(Promise.resolve());
  useEffect(() => {
    if (key === undefined) {
      setSaid(undefined);
      return;
    }
    // Asked about something else meanwhile: what comes for this is not shown.
    let past = false;
    const ask = async () => {
      if (past) return;
      try {
        const change = JSON.parse(key) as Body<"post", "/rules/touches">;
        const got = await api.post("/rules/touches", {}, change, { version });
        if (!past) setSaid({ key, touches: got.value });
      } catch (thrown) {
        if (past) return;
        const problem = toProblem(thrown);
        // Somebody else changed the rules: they are read again, and then asked about again.
        if (problem.code === "version_old") void readAgain();
        else setSaid({ key, ...(refusal.test(problem.code) ? { problem } : {}) });
      }
    };
    const timer = setTimeout(() => {
      before.current = before.current.then(ask);
    }, PAUSE);
    return () => {
      past = true;
      clearTimeout(timer);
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
  /**
   * Of a change: what it makes stricter, for when nobody counted; what that means for who is signed
   * in, which nobody counts; and what it loosens.
   */
  sentences: (change: C) => { stricter: string[]; signedIn: string[]; looser: string[] };
}) => {
  const key = change === undefined ? undefined : JSON.stringify(change);
  const said = useTouches(key, version);
  if (key === undefined) return null;
  if (said?.problem !== undefined && said.key === refused) return null;

  const lines = (): string[] => {
    if (said === undefined) return [text.counting];
    if (said.problem !== undefined) {
      const { title, detail, fix } = said.problem;
      return [title, detail, fix ?? ""].filter((line) => line !== "");
    }
    const { stricter, signedIn, looser } = sentences(JSON.parse(said.key) as C);
    const { touches } = said;
    if (touches === undefined) {
      const unsaid = stricter.length > 0 ? [text.notCounted] : [];
      return [...stricter, ...signedIn, ...looser, ...unsaid];
    }
    const counted = worse(touches).map(([what, people]) => text[what](people));
    // Who joined lately is in no count, so it is said wherever a count could be missing them.
    const stricterOrWorse = stricter.length > 0 || counted.length > 0;
    const missing = stricterOrWorse && touches.joined_lately > 0;
    const nobody = stricter.length > 0 && counted.length === 0;
    return [
      ...counted,
      ...(nobody ? [missing ? text.nothingCounted : text.nothing] : []),
      ...(missing ? [text.joined(touches.joined_lately)] : []),
      ...signedIn,
      ...looser,
    ];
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

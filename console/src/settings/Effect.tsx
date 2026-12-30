import { useEffect, useRef, useState } from "react";
import type { Body } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { readAgain } from "../api/read.ts";
import { Button } from "../kit/Button.tsx";
import { moveFocus } from "../lib/focus.ts";
import { type Problem, toProblem } from "../lib/problem.ts";
import { words as text } from "./Effect.words.ts";
import { type Touches, worse } from "./touches.ts";
import { words } from "./words.ts";

/** How long after a tick or a letter it is asked. */
const PAUSE = 400;
/** What Save would be refused with too, which is worth saying before it is pressed. */
const refusal = /^(rules_|value_|only_outside_)/;

/** The last answer, and what it was asked about. Neither of the two: nobody could count. */
interface Said {
  key: string;
  version: string | undefined;
  tried: number;
  touches?: Touches;
  problem?: Problem;
}

/**
 * Asks about the change after a short pause, one question at a time. Gives the answer about what
 * would be saved now, never one about something else, and how to ask once more.
 */
export const useTouches = (key: string | undefined, version: string | undefined) => {
  const api = useApi();
  const [said, setSaid] = useState<Said>();
  const [tried, setTried] = useState(0);
  const before = useRef<Promise<void>>(Promise.resolve());
  useEffect(() => {
    if (key === undefined) {
      setSaid(undefined);
      return;
    }
    // Asked about something else meanwhile: what comes for this is not shown.
    let past = false;
    const asked = { key, version, tried };
    const ask = async () => {
      if (past) return;
      try {
        const change = JSON.parse(key) as Body<"post", "/rules/touches">;
        const got = await api.post("/rules/touches", {}, change, { version });
        if (!past) setSaid({ ...asked, touches: got.value });
      } catch (thrown) {
        if (past) return;
        const problem = toProblem(thrown);
        // Somebody else changed the rules: they are read again, and then asked about again.
        if (problem.code === "version_old") void readAgain();
        else setSaid({ ...asked, ...(refusal.test(problem.code) ? { problem } : {}) });
      }
    };
    const timer = setTimeout(() => {
      before.current = before.current.then(ask);
    }, PAUSE);
    return () => {
      past = true;
      clearTimeout(timer);
    };
  }, [api, key, version, tried]);
  const now = said?.key === key && said?.version === version && said?.tried === tried;
  return { said: now ? said : undefined, again: () => setTried((times) => times + 1) };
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
  const { said, again } = useTouches(key, version);
  const block = useRef<HTMLDivElement>(null);
  if (key === undefined) return null;
  if (said?.problem !== undefined && said.key === refused) return null;

  const lines = (): string[] => {
    if (said === undefined) return [text.counting];
    if (said.problem !== undefined) {
      const { title, detail, fix } = said.problem;
      return [title, detail, fix ?? ""].filter((line) => line !== "");
    }
    const { stricter, signedIn, looser } = sentences(JSON.parse(key) as C);
    const { touches } = said;
    if (touches === undefined) {
      const unsaid = stricter.length > 0 ? [text.notCounted] : [];
      return [...stricter, ...signedIn, ...looser, ...unsaid];
    }
    const counted = worse(touches).map(([what, people]) => text[what](people));
    // Who is counted apart is in no count, so it is said wherever a count could be missing them.
    const stricterOrWorse = stricter.length > 0 || counted.length > 0;
    const apart = stricterOrWorse
      ? [
          ...(touches.joined_lately > 0 ? [text.joined(touches.joined_lately)] : []),
          ...(touches.address_not_said > 0 ? [text.notSaid(touches.address_not_said)] : []),
        ]
      : [];
    const nobody = stricter.length > 0 && counted.length === 0;
    return [
      ...counted,
      ...(nobody ? [apart.length > 0 ? text.nothingCounted : text.nothing] : []),
      ...apart,
      ...signedIn,
      ...looser,
    ];
  };
  const shown = lines();
  const countAgain = () => {
    // The button goes, and the focus would go with it.
    moveFocus(block.current);
    again();
  };
  return (
    <div className="effect" role="status" ref={block} tabIndex={-1}>
      <h3>{words.does}</h3>
      {shown.map((line) => (
        <p key={line}>{line}</p>
      ))}
      {shown.includes(text.notCounted) && (
        <div className="buttons">
          <Button onClick={countAgain}>{text.again}</Button>
        </div>
      )}
    </div>
  );
};

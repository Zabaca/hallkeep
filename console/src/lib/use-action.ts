import { useCallback, useEffect, useRef, useState } from "react";
import { type Problem, toProblem } from "./problem.ts";

/**
 * Something a person asked for that takes a moment. While it runs, asking again does
 * nothing; if it fails the problem stays until the next try.
 */
export const useAction = () => {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<Problem>();
  const running = useRef(false);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const run = useCallback(async (action: () => unknown): Promise<boolean> => {
    if (running.current) return false;
    running.current = true;
    setBusy(true);
    setProblem(undefined);
    try {
      await action();
      return true;
    } catch (thrown) {
      // A copy, so that the same failure twice is still a new one to whoever watches.
      if (alive.current) setProblem({ ...toProblem(thrown) });
      return false;
    } finally {
      running.current = false;
      if (alive.current) setBusy(false);
    }
  }, []);

  const clear = useCallback(() => setProblem(undefined), []);
  return { busy, problem, run, clear };
};

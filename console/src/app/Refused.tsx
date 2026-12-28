import { type RefObject, useState } from "react";
import { ProblemView } from "../kit/ProblemView.tsx";
import { moveFocus } from "../lib/focus.ts";
import { type Problem, toProblem } from "../lib/problem.ts";

interface Refusal {
  of: string;
  problem: Problem;
}

/**
 * What could not be done with somebody who was found by typing. Their line goes with the next letter,
 * so it is told under the field, with their name, until it is put away or the same is tried again.
 */
export const useRefused = (field: RefObject<HTMLElement | null>) => {
  const [all, setAll] = useState<readonly Refusal[]>([]);
  const putAway = (of: string) => setAll((now) => now.filter((one) => one.of !== of));
  return {
    /** Does it. Says whether it was done, and if not keeps why under `title`. */
    attempt: async (of: string, title: (why: string) => string, action: () => Promise<unknown>) => {
      putAway(of);
      try {
        await action();
        return true;
      } catch (thrown) {
        const problem = toProblem(thrown);
        const told = { of, problem: { ...problem, title: title(problem.title) } };
        setAll((now) => [...now.filter((one) => one.of !== of), told]);
        return false;
      }
    },
    shown: all.map(({ of, problem }) => (
      <ProblemView
        key={of}
        problem={problem}
        onPutAway={() => {
          // The button goes, and the focus would go with it.
          moveFocus(field.current?.querySelector("input"));
          putAway(of);
        }}
      />
    )),
  };
};

import type { Read } from "../api/read.ts";
import { ProblemError } from "../lib/problem.ts";

const isOlder = /^(version_old|goes_for_good)$/;

/**
 * One press that rests on what was read: it is held to that version. When somebody else changed the
 * thing meanwhile, or more goes with it by now than was said, nothing happens, they are told, and what is there now is read, so that the next
 * press rests on that.
 */
export const heldTo = async (
  read: Pick<Read<unknown>, "version" | "fresh">,
  act: (version: string | undefined) => Promise<unknown>,
): Promise<void> => {
  try {
    await act(read.version);
  } catch (thrown) {
    if (thrown instanceof ProblemError && isOlder.test(thrown.problem.code)) {
      await read.fresh();
    }
    throw thrown;
  }
};

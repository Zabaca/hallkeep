import { whoAmI } from "../api/client.ts";
import { readAgain } from "../api/read.ts";
import { leaveFor } from "../lib/leaving.ts";
import { ProblemError } from "../lib/problem.ts";
import { nowSignedIn } from "./who.ts";

/** To the server's own sign-in page, and from there back to this address. */
export const goSignIn = (): void => {
  const { pathname, search } = window.location;
  leaveFor(`/console/_sign-in?to=${encodeURIComponent(pathname + search)}`);
};

/** The same, unless they have signed in meanwhile, as in another tab. True when they can go on. */
export const signInAgain = async (caller: string): Promise<boolean> => {
  try {
    const { value } = await whoAmI();
    if (value.organizations.some((one) => one.caller_id === caller)) {
      await readAgain();
      return true;
    }
    if (value.organizations.every((one) => one.role !== null)) {
      // Someone else did, and nothing of this page is theirs. It stays, and they are told.
      nowSignedIn(value.organizations);
      return true;
    }
  } catch (thrown) {
    if (!(thrown instanceof ProblemError) || thrown.problem.code === "unreachable") throw thrown;
  }
  goSignIn();
  return false;
};

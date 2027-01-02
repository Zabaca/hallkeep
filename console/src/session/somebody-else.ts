import type { MyOrganization } from "../api/client.ts";

/**
 * Whether who is signed in now is another person than who `was`. A person has an id of their own in each organization,
 * and none where it asks for another sign-in first.
 */
export const isSomebodyElse = (
  was: readonly Pick<MyOrganization, "id" | "caller_id" | "role">[],
  is: readonly Pick<MyOrganization, "id" | "caller_id" | "role">[],
): boolean => {
  const before = new Map(
    was.flatMap((one) => (one.caller_id === null ? [] : [[one.id, one.caller_id]])),
  );
  const both = is.filter((one) => one.caller_id !== null && before.has(one.id));
  if (both.length > 0) return both.some((one) => before.get(one.id) !== one.caller_id);
  // Nowhere both: somebody else, unless one of theirs now asks for more before it says who is there.
  return before.size > 0 && !is.some((one) => one.role === null && before.has(one.id));
};

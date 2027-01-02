import type { MyOrganization } from "../api/client.ts";

/**
 * Whether who is signed in now may be another person than who `was`: it is another, or nothing says that it is not. A
 * person has an id of their own in each organization, and none where it asks for another sign-in first.
 */
export const mayBeSomebodyElse = (
  was: readonly Pick<MyOrganization, "id" | "caller_id">[],
  is: readonly Pick<MyOrganization, "id" | "caller_id">[],
): boolean => {
  const before = new Map(
    was.flatMap((one) => (one.caller_id === null ? [] : [[one.id, one.caller_id]])),
  );
  const both = is.filter((one) => one.caller_id !== null && before.has(one.id));
  if (both.length > 0) return both.some((one) => before.get(one.id) !== one.caller_id);
  return before.size > 0;
};

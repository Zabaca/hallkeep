import type { components } from "../api/schema.ts";
import type { Method } from "./usual.ts";

type Login = components["schemas"]["OutsideLogin"];

/** Whether nothing but an outside login counts. */
export const onlyOutside = (methods: readonly Method[]): boolean =>
  methods.length === 1 && methods[0] === "outside_login";

/** These two never say when somebody signed in there, so no app's new sign-in comes of them. */
const UNTIMED: readonly Login["kind"][] = ["google", "github"];

/** What the logins that are on are called: all of them, and those that never say when. */
export const outsideNames = (logins: readonly Login[], other: string) => {
  const on = logins.filter((login) => login.enabled);
  const all = (some: readonly string[]) => some.join(" or ");
  return {
    all,
    name: on.length === 0 ? other : all(on.map((login) => login.title)),
    untimed: on.filter((login) => UNTIMED.includes(login.kind)).map((login) => login.title),
  };
};

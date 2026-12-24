import { type Area, MOST_FOUND } from "../app/area.ts";
import { isReference } from "../find/match.ts";
import { shortTime } from "../lib/time.ts";
import { words } from "./Reference.words.ts";

/** Its page comes with ticket 24. Until then an entry is found by its reference alone. */
export const area: Area = {
  path: "audit-log",
  title: words.log,
  place: "more",
  order: 90,
  needs: "read_audit_log",
  things: {
    reference: {
      title: words.kind,
      needs: "read_audit_log",
      part: () => import("./Reference.tsx"),
    },
  },
  finds: {
    title: words.finds,
    order: 10,
    needs: "read_audit_log",
    when: isReference,
    look: async (api, reference, signal) => {
      const asked = { reference, limit: MOST_FOUND };
      const { value } = await api.get("/audit-log", {}, asked, { signal });
      return {
        more: value.next !== null,
        items: value.items.map((one) => ({
          id: `reference.${one.reference}`,
          kind: "find",
          title: one.sentence.replace(/\.$/, ""),
          note: shortTime(new Date(one.at), new Date()),
        })),
      };
    },
  },
};

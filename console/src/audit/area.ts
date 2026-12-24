import type { Area } from "../app/area.ts";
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
};

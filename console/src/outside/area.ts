import type { Area } from "../app/area.ts";
import { words } from "./area.words.ts";

/** In no menu: it is opened from Settings, and each login beside that. */
export const area: Area = {
  path: "outside-logins",
  title: words.all,
  place: "more",
  order: 31,
  needs: "read",
  things: {
    "outside-logins": { title: words.all, needs: "read", part: () => import("./List.tsx") },
    outside: { title: words.one, needs: "read", part: () => import("./One.tsx") },
    "new-outside": {
      title: words.add,
      needs: "change_organization",
      part: () => import("./Add.tsx"),
    },
  },
  jobs: [
    {
      title: words.add,
      words: words.addWords,
      needs: "change_organization",
      to: "settings?open=outside-logins",
    },
  ],
};

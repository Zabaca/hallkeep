import type { Area } from "../app/area.ts";
import { words } from "./groups.words.ts";

export const area: Area = {
  path: "groups",
  title: words.title,
  place: "more",
  order: 10,
  needs: "read",
  screen: () => import("./Groups.tsx"),
  things: {
    group: { title: words.kind, needs: "read", part: () => import("./Group.tsx") },
    "new-group": {
      title: words.adding.title,
      needs: "manage_groups",
      part: () => import("./AddGroup.tsx"),
    },
  },
  jobs: [
    {
      title: words.add,
      words: words.adding.otherWords,
      needs: "manage_groups",
      to: "groups?open=new-group",
    },
  ],
};

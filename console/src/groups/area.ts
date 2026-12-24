import { type Area, MOST_FOUND } from "../app/area.ts";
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
  finds: {
    title: words.title,
    order: 40,
    needs: "read",
    look: async (api, search, signal) => {
      const { value } = await api.get("/groups", {}, { search, limit: MOST_FOUND }, { signal });
      return {
        more: value.next !== null,
        items: value.items.map((one) => ({
          id: `group.${one.id}`,
          kind: "group",
          title: one.title,
          note: one.name,
        })),
      };
    },
  },
  told: words.told,
  fixes: words.fixes,
};
